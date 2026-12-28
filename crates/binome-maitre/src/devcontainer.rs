//! Lire un `devcontainer.json` (<https://containers.dev>) et en faire un
//! [`Modele`]. Il vient du projet : un agent a pu l'écrire. Rien de ce qu'il
//! demande ne donne un droit de plus ; ce que Binome n'applique pas est dit.

use binome_langue::tr;
use std::collections::BTreeMap;

use serde_json::{Map, Value};

use crate::modele::{Etape, Modele, Moment, Origine};
use crate::nom_valable;
use crate::projet::DOSSIER;

/// Un fichier lu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lu {
    pub modele: Modele,
    /// Ce qui n'est pas appliqué, dans l'ordre alphabétique des clés.
    pub laisse: Vec<Laisse>,
}

/// Une demande laissée de côté : la clé, et pourquoi.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Laisse {
    pub cle: String,
    pub raison: Raison,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Raison {
    #[error("{}", tr!("donnerait des droits sur la machine"))]
    Droits,
    #[error("{}", tr!("se lancerait hors du conteneur"))]
    Dehors,
    #[error("{}", tr!("lirait un fichier ou une variable de la machine"))]
    Machine,
    #[error("{}", tr!("Binome ne sait pas encore le faire"))]
    Inconnu,
    #[error("{}", tr!("la valeur n'est pas de la forme attendue"))]
    Forme,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Erreur {
    #[error("{}", tr!("Le fichier devcontainer.json est illisible : {}", .0))]
    Json(String),
    #[error("{}", tr!("Le fichier devcontainer.json ne donne ni « image », ni « build », ni « dockerComposeFile » avec « service »."))]
    SansImage,
    #[error("{}", tr!("Le chemin « {} » sort du projet.", .0))]
    Chemin(String),
}

/// Sans effet sur le conteneur : rien à dire.
const SANS_EFFET: [&str; 10] = [
    "$schema",
    "customizations",
    "hostRequirements",
    "init",
    "otherPortsAttributes",
    "overrideCommand",
    "portsAttributes",
    "shutdownAction",
    "updateRemoteUserUID",
    "waitFor",
];

/// Les commandes, dans l'ordre où elles se lancent.
const COMMANDES: [(&str, Moment); 5] = [
    ("onCreateCommand", Moment::Creation),
    ("updateContentCommand", Moment::Creation),
    ("postCreateCommand", Moment::Creation),
    ("postStartCommand", Moment::Demarrage),
    ("postAttachCommand", Moment::Arrivee),
];

/// Lit `texte`, le fichier rangé dans `dossier` (son chemin dans le projet,
/// `.devcontainer` le plus souvent, vide à la racine). `projet` : le nom du
/// projet, pour les variables.
pub fn lire(texte: &str, dossier: &str, projet: &str) -> Result<Lu, Erreur> {
    let v: Value =
        serde_json::from_str(&sans_commentaires(texte)).map_err(|e| Erreur::Json(e.to_string()))?;
    let Value::Object(cles) = v else {
        return Err(Erreur::Json(tr!("ce n'est pas un objet").into()));
    };
    let mut lecteur = Lecteur {
        dossier,
        espace: DOSSIER.into(),
        projet,
        env: BTreeMap::new(),
        laisse: vec![],
    };
    if let Some(espace) = cles.get("workspaceFolder") {
        match lecteur.texte("workspaceFolder", espace) {
            Some(e) if e.starts_with('/') && !e.contains([',', ':', '"']) => lecteur.espace = e,
            Some(_) => lecteur.laisser("workspaceFolder", Raison::Forme),
            None => {}
        }
    }
    let origine = lecteur.origine(&cles)?;
    let mut modele = Modele::nouveau(projet, origine);
    modele.dossier = lecteur.espace.clone();
    // `remoteEnv` peut citer `containerEnv`, et passe devant lui.
    for cle in ["containerEnv", "remoteEnv"] {
        if let Some(valeur) = cles.get(cle) {
            lecteur.variables(cle, valeur);
        }
    }
    for (cle, valeur) in &cles {
        match cle.as_str() {
            "name" => {
                if let Some(nom) = lecteur.texte(cle, valeur) {
                    modele.nom = nom;
                }
            }
            // `remoteUser` est celui qui travaille : il passe devant.
            "remoteUser" | "containerUser" => {
                let nom = lecteur.texte(cle, valeur);
                if cle == "remoteUser" || !cles.contains_key("remoteUser") {
                    modele.utilisateur = nom;
                }
            }
            "forwardPorts" | "appPort" => lecteur.ports(cle, valeur, &mut modele.ports),
            "mounts" => lecteur.montages(valeur, &mut modele.volumes),
            "privileged" | "capAdd" | "securityOpt" | "runArgs" => {
                if *valeur != Value::Bool(false) {
                    lecteur.laisser(cle, Raison::Droits);
                }
            }
            "initializeCommand" => lecteur.laisser(cle, Raison::Dehors),
            "workspaceMount" => lecteur.laisser(cle, Raison::Machine),
            _ if LUES_AILLEURS.contains(&cle.as_str()) || SANS_EFFET.contains(&cle.as_str()) => {}
            _ => lecteur.laisser(cle, Raison::Inconnu),
        }
    }
    for (cle, moment) in COMMANDES {
        if let Some(valeur) = cles.get(cle) {
            let programmes = lecteur.commandes(cle, valeur);
            modele.etapes.extend(
                programmes
                    .into_iter()
                    .map(|programme| Etape { moment, programme }),
            );
        }
    }
    modele.env = lecteur.env;
    let mut laisse = lecteur.laisse;
    laisse.sort_by(|a, b| a.cle.cmp(&b.cle));
    laisse.dedup();
    Ok(Lu { modele, laisse })
}

/// Traitées à part de la grande boucle.
const LUES_AILLEURS: [&str; 15] = [
    "build",
    "containerEnv",
    "context",
    "dockerComposeFile",
    "dockerFile",
    "image",
    "onCreateCommand",
    "postAttachCommand",
    "postCreateCommand",
    "postStartCommand",
    "remoteEnv",
    "runServices",
    "service",
    "updateContentCommand",
    "workspaceFolder",
];

struct Lecteur<'a> {
    dossier: &'a str,
    /// Où le projet est monté dans le conteneur.
    espace: String,
    projet: &'a str,
    env: BTreeMap<String, String>,
    laisse: Vec<Laisse>,
}

impl Lecteur<'_> {
    fn laisser(&mut self, cle: &str, raison: Raison) {
        self.laisse.push(Laisse {
            cle: cle.into(),
            raison,
        });
    }

    /// Un texte, ses variables remplacées ; autre chose est laissé de côté.
    fn texte(&mut self, cle: &str, valeur: &Value) -> Option<String> {
        match valeur.as_str() {
            Some(t) => Some(self.remplacer(cle, t)),
            None => {
                self.laisser(cle, Raison::Forme);
                None
            }
        }
    }

    /// Un texte, ou une liste de textes.
    fn textes(&mut self, cle: &str, valeur: &Value) -> Vec<String> {
        let liste = match valeur {
            Value::Array(liste) => liste.as_slice(),
            seul => std::slice::from_ref(seul),
        };
        liste.iter().filter_map(|v| self.texte(cle, v)).collect()
    }

    /// Remplace les `${…}` connus. Une variable de la machine n'est jamais lue :
    /// elle vaut ce que le fichier donne par défaut, ou rien.
    fn remplacer(&mut self, cle: &str, texte: &str) -> String {
        let mut sortie = String::new();
        let mut reste = texte;
        while let Some((avant, suite)) = reste.split_once("${") {
            let Some((nom, apres)) = suite.split_once('}') else {
                break;
            };
            sortie.push_str(avant);
            reste = apres;
            let mut parties = nom.splitn(3, ':');
            let genre = parties.next().unwrap_or_default();
            let variable = parties.next().unwrap_or_default();
            let defaut = parties.next().unwrap_or_default();
            match genre {
                "localWorkspaceFolder" | "containerWorkspaceFolder" => {
                    sortie.push_str(&self.espace);
                }
                "localWorkspaceFolderBasename" | "containerWorkspaceFolderBasename" => {
                    sortie.push_str(self.projet);
                }
                "devcontainerId" => sortie.push_str("binome"),
                "containerEnv" => {
                    let connue = self.env.get(variable).map(String::as_str);
                    sortie.push_str(connue.unwrap_or(defaut));
                    if connue.is_none() && defaut.is_empty() {
                        // Une variable de l'image, `PATH` par exemple.
                        self.laisser(cle, Raison::Inconnu);
                    }
                }
                _ => {
                    sortie.push_str(defaut);
                    self.laisser(cle, Raison::Machine);
                }
            }
        }
        sortie + reste
    }

    /// Un chemin du fichier, ramené au dossier du projet.
    fn chemin(&self, base: &str, chemin: &str) -> Result<String, Erreur> {
        let hors = || Erreur::Chemin(chemin.into());
        if chemin.starts_with('/') {
            return Err(hors());
        }
        let mut parties: Vec<&str> = vec![];
        for partie in base.split('/').chain(chemin.split('/')) {
            match partie {
                "" | "." => {}
                ".." => {
                    parties.pop().ok_or_else(hors)?;
                }
                _ => parties.push(partie),
            }
        }
        if parties.is_empty() {
            return Ok(".".into());
        }
        Ok(parties.join("/"))
    }

    fn origine(&mut self, cles: &Map<String, Value>) -> Result<Origine, Erreur> {
        if let Some(fichiers) = cles.get("dockerComposeFile") {
            let service = cles.get("service").ok_or(Erreur::SansImage)?;
            let service = self.texte("service", service).ok_or(Erreur::SansImage)?;
            let fichiers = self.textes("dockerComposeFile", fichiers);
            let services = cles
                .get("runServices")
                .map(|v| self.textes("runServices", v))
                .unwrap_or_default();
            return Ok(Origine::Compose {
                fichiers: fichiers
                    .iter()
                    .map(|f| self.chemin(self.dossier, f))
                    .collect::<Result<_, _>>()?,
                service,
                services,
            });
        }
        // `dockerFile` et `context` à la racine : l'ancienne écriture.
        let vide = Value::Null;
        let fabrique = cles.get("build").unwrap_or(&vide);
        let fichier = fabrique
            .get("dockerfile")
            .or_else(|| cles.get("dockerFile"));
        if let Some(fichier) = fichier {
            let fichier = self.texte("build", fichier).ok_or(Erreur::SansImage)?;
            let contexte = fabrique.get("context").or_else(|| cles.get("context"));
            let contexte = contexte
                .and_then(|c| self.texte("build", c))
                .unwrap_or_default();
            let mut arguments = BTreeMap::new();
            for (nom, valeur) in fabrique
                .get("args")
                .and_then(Value::as_object)
                .into_iter()
                .flatten()
            {
                if let Some(valeur) = self.texte("build", valeur) {
                    arguments.insert(nom.clone(), valeur);
                }
            }
            if fabrique.get("options").is_some() {
                self.laisser("build.options", Raison::Droits);
            }
            let etape = fabrique.get("target").and_then(|e| self.texte("build", e));
            return Ok(Origine::Fabrique {
                fichier: self.chemin(self.dossier, &fichier)?,
                contexte: self.chemin(self.dossier, &contexte)?,
                arguments,
                etape,
            });
        }
        cles.get("image")
            .and_then(|image| self.texte("image", image))
            .map(Origine::Image)
            .ok_or(Erreur::SansImage)
    }

    fn variables(&mut self, cle: &str, valeur: &Value) {
        let Some(variables) = valeur.as_object() else {
            return self.laisser(cle, Raison::Forme);
        };
        for (nom, valeur) in variables {
            // `null` retire la variable.
            if valeur.is_null() {
                self.env.remove(nom);
            } else if nom.is_empty() || nom.contains('=') {
                self.laisser(cle, Raison::Forme);
            } else {
                let avant = self.laisse.len();
                let valeur = self.texte(cle, valeur);
                // Une valeur dont il manque un morceau ferait plus de mal que
                // pas de valeur : `PATH` sans celui de l'image, par exemple.
                let entiere = self.laisse[avant..]
                    .iter()
                    .all(|l| l.raison != Raison::Inconnu);
                if let Some(valeur) = valeur.filter(|_| entiere) {
                    self.env.insert(nom.clone(), valeur);
                }
            }
        }
    }

    /// `3000`, `"3000"` ou `"3000:3000"` : celui du conteneur. Un port d'un autre
    /// service (`"db:5432"`) est laissé de côté.
    fn ports(&mut self, cle: &str, valeur: &Value, ports: &mut Vec<u16>) {
        let liste = match valeur {
            Value::Array(liste) => liste.as_slice(),
            seul => std::slice::from_ref(seul),
        };
        for port in liste {
            let texte = match port {
                Value::String(t) => t.clone(),
                autre => autre.to_string(),
            };
            let (dehors, dedans) = texte.split_once(':').unwrap_or(("0", &texte));
            match (dehors.parse::<u16>(), dedans.parse::<u16>()) {
                (Ok(_), Ok(port)) if port > 0 => {
                    if !ports.contains(&port) {
                        ports.push(port);
                    }
                }
                _ => self.laisser(cle, Raison::Forme),
            }
        }
    }

    /// Seuls les volumes : un dossier de la machine ne se donne pas ainsi.
    fn montages(&mut self, valeur: &Value, volumes: &mut BTreeMap<String, String>) {
        let Some(liste) = valeur.as_array() else {
            return self.laisser("mounts", Raison::Forme);
        };
        for montage in liste {
            let champs: BTreeMap<String, String> = match montage {
                Value::String(texte) => texte
                    .split(',')
                    .filter_map(|champ| champ.split_once('='))
                    .map(|(nom, valeur)| (nom.trim().into(), valeur.trim().into()))
                    .collect(),
                autre => autre
                    .as_object()
                    .into_iter()
                    .flatten()
                    .filter_map(|(nom, v)| Some((nom.clone(), v.as_str()?.to_string())))
                    .collect(),
            };
            let champ = |noms: [&str; 3]| {
                noms.iter()
                    .find_map(|nom| champs.get(*nom))
                    .cloned()
                    .unwrap_or_default()
            };
            if champ(["type", "type", "type"]) != "volume" {
                self.laisser("mounts", Raison::Machine);
                continue;
            }
            let nom = self.remplacer("mounts", &champ(["source", "src", "src"]));
            let cible = self.remplacer("mounts", &champ(["target", "destination", "dst"]));
            if nom_valable(&nom) && cible.starts_with('/') {
                volumes.insert(nom, cible);
            } else {
                self.laisser("mounts", Raison::Forme);
            }
        }
    }

    /// Un texte passe par le shell, une liste non ; un objet en donne plusieurs.
    fn commandes(&mut self, cle: &str, valeur: &Value) -> Vec<Vec<String>> {
        match valeur {
            Value::Object(plusieurs) => plusieurs
                .values()
                .filter(|v| !v.is_object())
                .flat_map(|v| self.commandes(cle, v))
                .collect(),
            Value::Array(_) => {
                let programme = self.textes(cle, valeur);
                (!programme.is_empty())
                    .then_some(programme)
                    .into_iter()
                    .collect()
            }
            seule => self
                .texte(cle, seule)
                .map(|t| vec!["/bin/sh".into(), "-c".into(), t])
                .into_iter()
                .collect(),
        }
    }
}

/// Le format accepte les commentaires et une virgule en trop avant `}` ou `]`.
/// Ils deviennent des espaces : les lignes d'une erreur restent justes.
fn sans_commentaires(texte: &str) -> String {
    let mut sortie: Vec<char> = Vec::with_capacity(texte.len());
    let mut caracteres = texte.trim_start_matches('\u{feff}').chars().peekable();
    // La dernière virgule, tant que rien ne la suit.
    let mut virgule: Option<usize> = None;
    while let Some(c) = caracteres.next() {
        match (c, caracteres.peek()) {
            ('"', _) => {
                virgule = None;
                sortie.push(c);
                while let Some(c) = caracteres.next() {
                    sortie.push(c);
                    if c == '\\' {
                        sortie.extend(caracteres.next());
                    } else if c == '"' {
                        break;
                    }
                }
            }
            ('/', Some('/')) => while caracteres.next_if(|c| *c != '\n').is_some() {},
            ('/', Some('*')) => {
                caracteres.next();
                let mut avant = ' ';
                for c in caracteres.by_ref() {
                    if c == '\n' {
                        sortie.push(c);
                    }
                    if avant == '*' && c == '/' {
                        break;
                    }
                    avant = c;
                }
                sortie.push(' ');
            }
            _ => {
                match c {
                    ',' => virgule = Some(sortie.len()),
                    '}' | ']' => {
                        if let Some(place) = virgule.take() {
                            sortie[place] = ' ';
                        }
                    }
                    _ if c.is_whitespace() => {}
                    _ => virgule = None,
                }
                sortie.push(c);
            }
        }
    }
    sortie.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn lu(v: Value) -> Lu {
        lire(&v.to_string(), ".devcontainer", "site").unwrap()
    }

    /// Avec une image, pour ne parler que du reste.
    fn avec(cle: &str, valeur: Value) -> Lu {
        lu(json!({"image": "i", cle: valeur}))
    }

    fn laisse(cle: &str, raison: Raison) -> Vec<Laisse> {
        vec![Laisse {
            cle: cle.into(),
            raison,
        }]
    }

    fn env(l: &Lu) -> Vec<(&str, &str)> {
        l.modele
            .env
            .iter()
            .map(|(n, v)| (n.as_str(), v.as_str()))
            .collect()
    }

    #[test]
    fn an_ordinary_file_becomes_a_model() {
        let texte = r#"// Un fichier comme on en trouve
        {
            "name": "Site // de test", /* sur
            deux lignes */
            "image": "mcr.microsoft.com/devcontainers/javascript-node:24",
            "forwardPorts": [3000, "8080", "9000:9001", 3000,],
            "remoteUser": "node",
            "containerUser": "root",
            "containerEnv": { "RACINE": "${containerWorkspaceFolder}/src" },
            "mounts": ["source=cache-${localWorkspaceFolderBasename},target=/cache,type=volume"],
            "postStartCommand": ["npm", "start"],
            "postCreateCommand": "npm ci && npm test",
            "customizations": { "vscode": {} },
        }"#;
        let l = lire(texte, ".devcontainer", "site").unwrap();
        assert_eq!(l.laisse, []);
        let m = l.modele;
        assert_eq!(m.nom, "Site // de test");
        assert_eq!(
            m.origine,
            Origine::Image("mcr.microsoft.com/devcontainers/javascript-node:24".into())
        );
        assert_eq!(m.ports, [3000, 8080, 9001]);
        assert_eq!(m.utilisateur.as_deref(), Some("node"));
        assert_eq!(m.env["RACINE"], "/projet/src");
        assert_eq!(m.volumes["cache-site"], "/cache");
        assert_eq!(m.dossier, "/projet");
        let etapes: Vec<_> = m
            .etapes
            .iter()
            .map(|e| (e.moment, e.programme.join(" ")))
            .collect();
        assert_eq!(
            etapes,
            [
                (Moment::Creation, "/bin/sh -c npm ci && npm test".into()),
                (Moment::Demarrage, "npm start".into()),
            ]
        );
    }

    #[test]
    fn nothing_gives_more_rights() {
        for (cle, valeur) in [
            ("privileged", json!(true)),
            ("capAdd", json!(["SYS_ADMIN"])),
            ("securityOpt", json!(["seccomp=unconfined"])),
            ("runArgs", json!(["--privileged"])),
        ] {
            assert_eq!(avec(cle, valeur).laisse, laisse(cle, Raison::Droits));
        }
        assert_eq!(avec("privileged", json!(false)).laisse, []);
        assert_eq!(
            avec("initializeCommand", json!("curl x")).laisse,
            laisse("initializeCommand", Raison::Dehors)
        );
        assert_eq!(
            avec("workspaceMount", json!("source=/,target=/x,type=bind")).laisse,
            laisse("workspaceMount", Raison::Machine)
        );
        assert_eq!(
            avec("features", json!({"x": {}})).laisse,
            laisse("features", Raison::Inconnu)
        );
    }

    #[test]
    fn what_is_left_aside_is_sorted_and_said_once() {
        let l = lu(json!({
            "image": "i", "runArgs": [], "features": {}, "forwardPorts": ["a", "b"],
        }));
        let cles: Vec<&str> = l.laisse.iter().map(|x| x.cle.as_str()).collect();
        assert_eq!(cles, ["features", "forwardPorts", "runArgs"]);
    }

    #[test]
    fn the_machine_is_never_read() {
        let l = avec(
            "containerEnv",
            json!({"A": "${localEnv:HOME}", "B": "x${localEnv:RIEN:defaut}y"}),
        );
        assert_eq!(env(&l), [("A", ""), ("B", "xdefauty")]);
        assert_eq!(l.laisse, laisse("containerEnv", Raison::Machine));
        for montage in [
            json!("source=/etc,target=/x,type=bind"),
            json!({"source": "/var/run/docker.sock", "target": "/x", "type": "bind"}),
            json!("source=a,target=/x"),
        ] {
            let l = avec("mounts", json!([montage]));
            assert!(l.modele.volumes.is_empty());
            assert_eq!(l.laisse, laisse("mounts", Raison::Machine));
        }
    }

    #[test]
    fn variables_are_replaced() {
        let l = lu(json!({
            "image": "i",
            "workspaceFolder": "/w",
            "containerEnv": {"A": "1", "B": "2", "C": "3"},
            "remoteEnv": {
                "A": "${containerEnv:B}/${localWorkspaceFolder}/${containerWorkspaceFolderBasename}",
                "C": null,
                "D": "${containerEnv:Z:d}",
                "PATH": "${containerEnv:PATH}:/x",
                "E": "${pas fini",
                "F": "id-${devcontainerId}",
            },
        }));
        assert_eq!(l.modele.dossier, "/w");
        assert_eq!(
            env(&l),
            [
                ("A", "2//w/site"),
                ("B", "2"),
                ("D", "d"),
                ("E", "${pas fini"),
                ("F", "id-binome"),
            ]
        );
        assert_eq!(l.laisse, laisse("remoteEnv", Raison::Inconnu));
    }

    #[test]
    fn a_built_image_stays_in_the_project() {
        let l = lu(json!({"build": {
            "dockerfile": "Dockerfile", "context": "..", "target": "dev",
            "args": {"V": "1", "N": 2}, "options": ["--network=host"],
        }}));
        assert_eq!(
            l.modele.origine,
            Origine::Fabrique {
                fichier: ".devcontainer/Dockerfile".into(),
                contexte: ".".into(),
                arguments: BTreeMap::from([("V".into(), "1".into())]),
                etape: Some("dev".into()),
            }
        );
        assert_eq!(
            l.laisse,
            [
                laisse("build", Raison::Forme),
                laisse("build.options", Raison::Droits)
            ]
            .concat()
        );
        // L'ancienne écriture, et un contexte par défaut.
        assert_eq!(
            lu(json!({"dockerFile": "./a/D"})).modele.origine,
            Origine::Fabrique {
                fichier: ".devcontainer/a/D".into(),
                contexte: ".devcontainer".into(),
                arguments: BTreeMap::new(),
                etape: None,
            }
        );
        let ancien = lu(json!({"dockerFile": "D", "context": "../src"}));
        assert!(
            matches!(ancien.modele.origine, Origine::Fabrique { contexte, .. } if contexte == "src")
        );
        for chemin in ["../../D", "/etc/passwd"] {
            let texte = json!({"build": {"dockerfile": chemin}}).to_string();
            assert_eq!(
                lire(&texte, ".devcontainer", "site"),
                Err(Erreur::Chemin(chemin.into()))
            );
        }
    }

    #[test]
    fn a_compose_file_names_its_service() {
        let l = lu(json!({
            "dockerComposeFile": ["../compose.yaml", "plus.yaml"],
            "service": "web",
            "runServices": ["db"],
        }));
        assert_eq!(
            l.modele.origine,
            Origine::Compose {
                fichiers: vec!["compose.yaml".into(), ".devcontainer/plus.yaml".into()],
                service: "web".into(),
                services: vec!["db".into()],
            }
        );
        assert_eq!(l.laisse, []);
        let seul = lu(json!({"dockerComposeFile": "c.yaml", "service": "web"}));
        assert!(
            matches!(seul.modele.origine, Origine::Compose { fichiers, services, .. }
                if fichiers == [".devcontainer/c.yaml"] && services.is_empty())
        );
    }

    #[test]
    fn a_file_without_an_image_is_refused() {
        for v in [
            json!({}),
            json!({"image": 3}),
            json!({"build": {}}),
            json!({"dockerComposeFile": "c.yaml"}),
        ] {
            assert_eq!(lire(&v.to_string(), "", "p"), Err(Erreur::SansImage), "{v}");
        }
        assert!(matches!(lire("[]", "", "p"), Err(Erreur::Json(_))));
        assert!(matches!(lire("{", "", "p"), Err(Erreur::Json(_))));
    }

    #[test]
    fn values_of_the_wrong_shape_are_said() {
        for (cle, valeur) in [
            ("name", json!(1)),
            ("workspaceFolder", json!("relatif")),
            ("workspaceFolder", json!("/a:b")),
            ("workspaceFolder", json!(1)),
            ("containerEnv", json!("A=1")),
            ("containerEnv", json!({"A=B": "1"})),
            ("containerEnv", json!({"": "1"})),
            ("containerEnv", json!({"A": {}})),
            ("forwardPorts", json!("db:5432")),
            ("forwardPorts", json!(0)),
            ("forwardPorts", json!(70000)),
            ("mounts", json!("source=a,target=/x,type=volume")),
            ("mounts", json!(["source=../a,target=/x,type=volume"])),
            ("mounts", json!(["source=a,target=x,type=volume"])),
            ("postStartCommand", json!(3)),
        ] {
            let l = avec(cle, valeur.clone());
            assert_eq!(l.laisse, laisse(cle, Raison::Forme), "{cle} {valeur}");
            let attendu = Modele::nouveau("site", Origine::Image("i".into()));
            assert_eq!(l.modele, attendu, "{cle} {valeur}");
        }
    }

    #[test]
    fn a_volume_is_written_in_two_ways() {
        let l = avec(
            "mounts",
            json!([
                {"source": "a", "target": "/a", "type": "volume"},
                "type=volume, src=b, dst=/b",
                "type=volume,source=c,destination=/c",
            ]),
        );
        let volumes: Vec<_> = l.modele.volumes.into_iter().collect();
        let attendu = [("a", "/a"), ("b", "/b"), ("c", "/c")];
        assert_eq!(
            volumes,
            attendu.map(|(n, c)| (n.to_string(), c.to_string()))
        );
    }

    #[test]
    fn a_command_has_three_forms() {
        let programmes = |v: Value| -> Vec<String> {
            let m = avec("postAttachCommand", v).modele;
            m.programmes(Moment::Arrivee).map(|p| p.join("|")).collect()
        };
        assert_eq!(programmes(json!("a b")), ["/bin/sh|-c|a b"]);
        assert_eq!(programmes(json!(["a", "b c"])), ["a|b c"]);
        assert_eq!(programmes(json!([])), Vec::<String>::new());
        assert_eq!(
            programmes(json!({"x": "a", "y": ["b", "c"], "z": {"w": "d"}})),
            ["/bin/sh|-c|a", "b|c"]
        );
    }

    #[test]
    fn the_work_user_wins_wherever_it_is_written() {
        let u = |v| lu(v).modele.utilisateur;
        assert_eq!(
            u(json!({"image": "i", "containerUser": "a"})),
            Some("a".into())
        );
        let deux = json!({"image": "i", "remoteUser": "b", "containerUser": "a"});
        assert_eq!(u(deux), Some("b".into()));
    }

    #[test]
    fn comments_and_trailing_commas_become_spaces() {
        for (avant, apres) in [
            (
                r#"{"a": "x // y /* z */ \" ,}"}"#,
                r#"{"a": "x // y /* z */ \" ,}"}"#,
            ),
            ("[1, 2, ]", "[1, 2  ]"),
            ("[1, // un\n]", "[1  \n]"),
            ("[1 /* a\n* / b */, 2]", "[1 \n , 2]"),
            ("[1,\"a\",2]", "[1,\"a\",2]"),
            ("{\"a\":[1,],}", "{\"a\":[1 ] }"),
            ("\u{feff}1", "1"),
            ("[\"a\",]", "[\"a\" ]"),
            ("4/2", "4/2"),
            ("/**/1", " 1"),
        ] {
            assert_eq!(sans_commentaires(avant), apres);
        }
    }

    #[test]
    fn each_reason_is_said_in_words() {
        assert_eq!(
            Raison::Droits.to_string(),
            "donnerait des droits sur la machine"
        );
        assert!(Erreur::SansImage.to_string().contains("« image »"));
    }
}
