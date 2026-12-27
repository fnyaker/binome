//! Le fichier Compose d'un projet (voir `docs/services.md`) : le lire, refuser
//! ce qui sortirait des conteneurs, et écrire celui que Binome lance vraiment.
//!
//! Le moteur de conteneurs ne lit jamais le fichier du projet : seulement ce
//! que Binome en a compris. Une clé inconnue est donc refusée, jamais passée
//! telle quelle.

use std::collections::BTreeMap;

use serde_json::{Map, Value, json};

/// Les noms habituels du fichier, dans l'ordre où Compose les cherche.
pub const FICHIERS: [&str; 4] = [
    "compose.yaml",
    "compose.yml",
    "docker-compose.yaml",
    "docker-compose.yml",
];
/// Le conteneur de Binome par où l'on entre dans les services.
pub const PASSERELLE: &str = "binome-passerelle";
/// Au plus tant de services : au-delà, ce n'est plus une application.
const SERVICES_MAX: usize = 30;
/// Les ports des bases et des files : rien à y montrer.
const SANS_PAGE: [u16; 8] = [1433, 3306, 5432, 5672, 6379, 9092, 11211, 27017];
/// Un secret du coffre, gardé par son nom jusqu'au lancement. Rien de ce qui se
/// lit ne peut contenir ces deux caractères : ils font refuser le fichier.
const SECRET: (char, char) = ('\u{1}', '\u{2}');
/// Le volume qui mène au dossier du projet.
const PROJET: &str = "binome-projet";

/// Ce que Binome sait du projet autour du fichier.
pub struct Monde<'a> {
    /// Les variables du fichier `.env`.
    pub variables: &'a BTreeMap<String, String>,
    /// Les noms des secrets donnés au projet.
    pub secrets: &'a [String],
    /// Où mène un chemin relatif, tous ses liens résolus, vu du dossier du
    /// projet (vide : lui-même) ; une erreur s'il en sort.
    pub chemin: &'a dyn Fn(&str) -> Result<String, String>,
    /// Le texte d'un fichier du projet.
    pub texte: &'a dyn Fn(&str) -> Result<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Port {
    /// Celui que le fichier publie sur le PC.
    pub pc: Option<u16>,
    pub conteneur: u16,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Service {
    pub nom: String,
    pub ports: Vec<Port>,
    /// Il se fabrique ici, au lieu de se télécharger.
    pub fabrique: bool,
    /// Son image, si le fichier la nomme.
    pub image: Option<String>,
    corps: Map<String, Value>,
}

/// Un fichier lu et accepté.
#[derive(Debug, Clone, PartialEq)]
pub struct Compose {
    pub services: Vec<Service>,
    /// Les volumes nommés, qui gardent les données d'un lancement à l'autre.
    pub volumes: Vec<String>,
    /// Les réseaux nommés, et s'ils sont fermés d'eux-mêmes.
    reseaux: BTreeMap<String, bool>,
    /// Ce que Binome a laissé de côté, sans danger.
    pub notes: Vec<String>,
}

/// Ce que Binome ajoute au moment de lancer.
#[derive(Debug, Default)]
pub struct Cadre<'a> {
    /// Le nom Compose, qui range conteneurs, réseaux et volumes.
    pub nom: &'a str,
    /// L'étiquette de chaque conteneur, pour l'arrêt d'urgence.
    pub etiquette: (&'a str, &'a str),
    /// Les services ne sortent pas sur Internet.
    pub ferme: bool,
    pub cpus: Option<&'a str>,
    pub memoire: Option<&'a str>,
    pub securite: &'a [&'a str],
    /// Le dossier du projet sur le PC, et le nom du volume qui y mène.
    pub projet: (&'a str, &'a str),
    /// La copie privée d'où se fabriquent les images.
    pub copie: &'a str,
    /// L'image de la passerelle, et le dossier de ses sockets sur le PC.
    pub passerelle: (&'a str, &'a str),
    /// Où ce dossier est monté dans la passerelle.
    pub sockets: &'a str,
    /// Le service et le port montrés, et le nom de leur socket.
    pub montre: Option<(&'a str, u16, &'a str)>,
}

/// La socket de la passerelle vers le port `conteneur` d'un service.
pub fn socket(service: &str, conteneur: u16) -> String {
    format!("{service}-{conteneur}.sock")
}

/// Le nom du conteneur d'un service.
pub fn conteneur(nom: &str, service: &str) -> String {
    format!("{nom}-{service}")
}

impl Compose {
    /// Lit le fichier `chemin`. Toutes les raisons d'un refus sont dites
    /// d'un coup.
    pub fn lire(chemin: &str, texte: &str, monde: &Monde) -> Result<Compose, Vec<String>> {
        let (brut, noms) = yaml(texte).map_err(|e| vec![format!("{chemin} illisible : {e}.")])?;
        let base = chemin.rsplit_once('/').map_or("", |(d, _)| d);
        if brut
            .iter()
            .any(|(k, v)| marque_dans(k) || cite_un_secret(v))
            || monde.variables.values().any(|v| marque_dans(v))
        {
            let refus = format!("{chemin} ou son .env contient un caractère de contrôle interdit.");
            return Err(vec![refus]);
        }
        let mut l = Lecture {
            monde,
            base,
            refus: Vec::new(),
            notes: Vec::new(),
        };
        let c = l.fichier(brut, &noms);
        match c {
            Some(c) if l.refus.is_empty() => Ok(Compose {
                notes: l.notes,
                ..c
            }),
            _ => Err(l.refus),
        }
    }

    /// Ce qu'une carte montre si la recette ne le dit pas : le premier port
    /// qui n'est pas celui d'une base.
    pub fn page(&self) -> Option<(&str, u16)> {
        self.services
            .iter()
            .flat_map(|s| s.ports.iter().map(move |p| (s.nom.as_str(), p.conteneur)))
            .find(|(_, p)| !SANS_PAGE.contains(p))
    }

    /// Le service et le port à montrer, d'après la recette.
    pub fn montrer(
        &self,
        service: Option<&str>,
        port: Option<u16>,
    ) -> Result<Option<(&str, u16)>, String> {
        let Some(nom) = service else {
            let seul = |p| self.services.iter().find(|s| s.a_le_port(p));
            return Ok(match port {
                None => self.page(),
                Some(p) => {
                    let s = seul(p).or(self.services.first());
                    s.map(|s| (s.nom.as_str(), p))
                }
            });
        };
        let s = self.services.iter().find(|s| s.nom == nom).ok_or_else(|| {
            let noms: Vec<&str> = self.services.iter().map(|s| s.nom.as_str()).collect();
            format!(
                "Le fichier Compose n'a pas de service « {nom} ». Services : {}.",
                noms.join(", ")
            )
        })?;
        let port = port.or(s.ports.first().map(|p| p.conteneur));
        let port = port.ok_or_else(|| {
            format!("Le service « {nom} » ne publie aucun port : donne « port » dans la recette.")
        })?;
        Ok(Some((&s.nom, port)))
    }

    /// Les services en une phrase, pour l'accord de l'humain.
    pub fn resume(&self) -> String {
        let un = |s: &Service| {
            let d_ou = match (&s.image, s.fabrique) {
                (_, true) => "fabriqué ici".to_string(),
                (Some(i), _) => i.clone(),
                (None, _) => String::new(),
            };
            format!("{} ({d_ou})", s.nom)
        };
        let tous: Vec<String> = self.services.iter().map(un).collect();
        tous.join(", ")
    }

    /// Les ports ouverts sur le PC : `(port du PC, socket de la passerelle)`.
    pub fn publies(&self) -> Vec<(u16, String)> {
        self.services
            .iter()
            .flat_map(|s| {
                s.ports
                    .iter()
                    .filter_map(|p| Some((p.pc?, socket(&s.nom, p.conteneur))))
            })
            .collect()
    }

    /// Les services qui partagent un dossier ou un fichier du projet, et pas le
    /// projet entier.
    pub fn partiels(&self) -> Vec<&str> {
        let partiel = |s: &&Service| s.montages().any(|m| !m.is_empty());
        let noms = self.services.iter().filter(partiel);
        noms.map(|s| s.nom.as_str()).collect()
    }

    /// D'où se fabriquent les images : chaque dossier, et son Dockerfile si le
    /// fichier le nomme ; vus du dossier du projet.
    pub fn contextes(&self) -> Vec<(&str, Option<&str>)> {
        let builds = self.services.iter().filter_map(|s| s.corps.get("build"));
        builds
            .map(|b| {
                let contexte = b["context"].as_str().unwrap_or_default();
                (contexte, b["dockerfile"].as_str())
            })
            .collect()
    }

    /// Le fichier que Binome lance, en JSON (du YAML valable). Un agent peut
    /// changer un dossier du projet en lien à tout moment : aucun chemin du
    /// projet, sauf le sien, n'y est donné au moteur de conteneurs.
    pub fn composition(&self, cadre: &Cadre) -> Value {
        let etiquettes = || json!({ (cadre.etiquette.0): cadre.etiquette.1 });
        let mut services = Map::new();
        let mut entrees: Vec<String> = Vec::new();
        let mut entree = |service: &str, port: u16, nom: &str| {
            entrees.push(format!("{service}:{port}={}/{nom}", cadre.sockets));
        };
        if let Some((service, port, nom)) = cadre.montre {
            entree(service, port, nom);
        }
        for s in &self.services {
            let mut corps = s.corps.clone();
            if let Some(b) = corps.get_mut("build").and_then(Value::as_object_mut) {
                for cle in ["context", "dockerfile"] {
                    if let Some(c) = b.get_mut(cle) {
                        *c = format!("{}/{}", cadre.copie, c.as_str().unwrap_or_default()).into();
                    }
                }
            }
            if let Some(montes) = corps.get_mut("volumes").and_then(Value::as_array_mut) {
                montes.iter_mut().for_each(|m| situer(m, cadre.projet.0));
            }
            corps.insert("container_name".into(), conteneur(cadre.nom, &s.nom).into());
            corps.insert("labels".into(), etiquettes());
            corps.insert("restart".into(), "no".into());
            if let Some(c) = cadre.cpus {
                corps.insert("cpus".into(), c.into());
            }
            if let Some(m) = cadre.memoire {
                corps.insert("mem_limit".into(), m.into());
            }
            corps.insert("security_opt".into(), json!(cadre.securite));
            services.insert(s.nom.clone(), corps.into());
            for p in &s.ports {
                entree(&s.nom, p.conteneur, &socket(&s.nom, p.conteneur));
            }
        }
        let (image, dossier) = cadre.passerelle;
        let mut reseaux: Vec<&str> = self.reseaux.keys().map(String::as_str).collect();
        if !reseaux.contains(&"default") {
            reseaux.push("default");
        }
        services.insert(
            PASSERELLE.into(),
            json!({
                "image": image,
                "container_name": conteneur(cadre.nom, PASSERELLE),
                "labels": etiquettes(),
                "restart": "no",
                "init": true,
                "command": ["binome-relais", "sleep", "infinity"],
                "environment": { "BINOME_ENTREES": entrees.join(",") },
                "volumes": [{ "type": "bind", "source": dossier, "target": cadre.sockets }],
                "security_opt": cadre.securite,
                "networks": reseaux,
            }),
        );
        let reseaux: Map<String, Value> = reseaux
            .iter()
            .map(|n| {
                let ferme = cadre.ferme || self.reseaux.get(*n) == Some(&true);
                (n.to_string(), json!({ "internal": ferme }))
            })
            .collect();
        let mut volumes: Map<String, Value> = self
            .volumes
            .iter()
            .map(|v| (v.clone(), json!({ "labels": etiquettes() })))
            .collect();
        if !self.partiels().is_empty() {
            let (dossier, volume) = cadre.projet;
            volumes.insert(
                PROJET.into(),
                json!({
                    "name": volume, "driver": "local",
                    "driver_opts": { "type": "none", "o": "bind", "device": dossier },
                }),
            );
        }
        let mut tout = json!({
            "name": cadre.nom, "services": services, "networks": reseaux, "volumes": volumes,
        });
        ecrire(&mut tout);
        tout
    }
}

/// Un dossier du projet, tel que le moteur le monte : le projet entier par son
/// chemin, le reste par un sous-chemin de son volume, d'où le moteur ne laisse
/// aucun lien sortir.
fn situer(montage: &mut Value, projet: &str) {
    if montage["type"] != "bind" {
        return;
    }
    let dedans = montage["source"].take();
    if dedans == "" {
        montage["source"] = projet.into();
        return;
    }
    montage["type"] = "volume".into();
    montage["source"] = PROJET.into();
    montage["volume"] = json!({ "subpath": dedans, "nocopy": true });
}

impl Service {
    /// Ce qu'il partage du projet.
    fn montages(&self) -> impl Iterator<Item = &str> {
        let tous = self.corps.get("volumes").and_then(Value::as_array);
        let binds = tous.into_iter().flatten().filter(|m| m["type"] == "bind");
        binds.filter_map(|m| m["source"].as_str())
    }

    fn a_le_port(&self, port: u16) -> bool {
        self.ports.iter().any(|p| p.conteneur == port)
    }
}

/// Le fichier en JSON, ses ancres et ses fusions résolues, et les noms des
/// services dans l'ordre où ils sont écrits (le JSON les range).
fn yaml(texte: &str) -> Result<(Map<String, Value>, Vec<String>), String> {
    let mut v: serde_norway::Value = serde_norway::from_str(texte).map_err(|e| e.to_string())?;
    v.apply_merge().map_err(|e| e.to_string())?;
    let noms = v
        .get("services")
        .and_then(|s| s.as_mapping())
        .map(|m| {
            m.keys()
                .filter_map(|k| k.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default();
    match serde_json::to_value(v).map_err(|e| e.to_string())? {
        Value::Object(o) => Ok((o, noms)),
        _ => Err("des services sont attendus".into()),
    }
}

/// Compose remplace encore les variables de ce qu'il lit : un `$` se double,
/// un secret redevient sa variable.
fn ecrire(v: &mut Value) {
    match v {
        Value::String(t) => {
            *t = t
                .replace('$', "$$")
                .replace(SECRET.0, "${")
                .replace(SECRET.1, "}");
        }
        Value::Array(l) => l.iter_mut().for_each(ecrire),
        Value::Object(o) => o.values_mut().for_each(ecrire),
        _ => {}
    }
}

fn marque_dans(texte: &str) -> bool {
    texte.contains([SECRET.0, SECRET.1])
}

fn cite_un_secret(v: &Value) -> bool {
    match v {
        Value::String(t) => marque_dans(t),
        Value::Array(l) => l.iter().any(cite_un_secret),
        Value::Object(o) => o.iter().any(|(k, v)| marque_dans(k) || cite_un_secret(v)),
        _ => false,
    }
}

/// Pourquoi une clé est refusée ; vide : Binome ne la connaît pas.
fn danger(cle: &str) -> &'static str {
    match cle {
        "privileged" => "donne au conteneur tous les droits sur le PC",
        "network_mode" => "sort le conteneur du réseau que Binome lui donne",
        "pid" | "ipc" | "uts" | "userns_mode" | "cgroup" | "cgroup_parent" => {
            "ouvre l'intérieur du PC au conteneur"
        }
        "cap_add" | "security_opt" | "sysctls" => "ajoute au conteneur des droits sur le PC",
        "devices" | "device_cgroup_rules" | "gpus" | "runtime" => {
            "donne au conteneur un appareil du PC"
        }
        "volumes_from" => "reprend les dossiers d'un autre conteneur",
        "use_api_socket" => SOCKET,
        "extends" | "include" => {
            "lit un autre fichier, que Binome ne vérifie pas : tout doit être dans celui-ci"
        }
        "secrets" | "configs" => {
            "n'est pas pris en charge : passe la valeur par « environment », et garde un secret dans le coffre de Binome"
        }
        _ => "",
    }
}

const SOCKET: &str =
    "donne le moteur de conteneurs du PC, ce qui vaut un accès complet au PC : jamais permis";

/// Gardées telles quelles : elles ne règlent que l'intérieur du conteneur.
const GARDEES: [&str; 18] = [
    "command",
    "entrypoint",
    "user",
    "working_dir",
    "hostname",
    "init",
    "tty",
    "stdin_open",
    "stop_signal",
    "stop_grace_period",
    "shm_size",
    "tmpfs",
    "read_only",
    "cap_drop",
    "healthcheck",
    "platform",
    "pull_policy",
    "expose",
];
/// Laissées de côté, et dites : Binome s'en charge, ou s'en passe.
const LAISSEES: [&str; 15] = [
    "container_name",
    "restart",
    "logging",
    "labels",
    "annotations",
    "deploy",
    "develop",
    "scale",
    "cpus",
    "cpu_shares",
    "mem_limit",
    "mem_reservation",
    "memswap_limit",
    "ulimits",
    "attach",
];

struct Lecture<'a> {
    monde: &'a Monde<'a>,
    /// Le dossier du fichier, d'où partent ses chemins.
    base: &'a str,
    refus: Vec<String>,
    notes: Vec<String>,
}

impl Lecture<'_> {
    fn refuser(&mut self, ou: &str, quoi: &str) {
        self.refus.push(format!("{ou} : {quoi}."));
    }

    /// Une clé refusée, avec sa raison.
    fn refuser_cle(&mut self, ou: &str, cle: &str) {
        let raison = match danger(cle) {
            "" => "n'est pas connu de Binome, qui ne lance que ce qu'il comprend",
            r => r,
        };
        self.refuser(ou, &format!("« {cle} » {raison}"));
    }

    fn noter(&mut self, ou: &str, cle: &str) {
        self.notes
            .push(format!("{ou} : « {cle} » est laissé de côté."));
    }

    fn fichier(&mut self, brut: Map<String, Value>, noms: &[String]) -> Option<Compose> {
        let mut services = Vec::new();
        let (mut volumes, mut reseaux) = (Vec::new(), BTreeMap::new());
        let mut brut = Value::Object(brut);
        self.remplacer("le fichier", &mut brut);
        for (cle, v) in brut.as_object()? {
            match cle.as_str() {
                "version" | "name" => {}
                c if c.starts_with("x-") => {}
                "services" => {
                    for nom in noms {
                        services.extend(self.service(nom, &v[nom]));
                    }
                }
                "volumes" => volumes = self.volumes(v),
                "networks" => reseaux = self.reseaux(v),
                c => self.refuser_cle("le fichier", c),
            }
        }
        if services.is_empty() && self.refus.is_empty() {
            self.refuser("le fichier", "aucun service à lancer");
        }
        if services.len() > SERVICES_MAX {
            self.refuser("le fichier", &format!("{SERVICES_MAX} services au plus"));
        }
        self.verifier_les_noms(&services, &volumes, &reseaux);
        Some(Compose {
            services,
            volumes,
            reseaux,
            notes: Vec::new(),
        })
    }

    /// Un service cite un volume ou un réseau : le fichier doit le déclarer.
    fn verifier_les_noms(
        &mut self,
        services: &[Service],
        volumes: &[String],
        reseaux: &BTreeMap<String, bool>,
    ) {
        for s in services {
            for v in s
                .corps
                .get("volumes")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                let nom = v["source"].as_str().filter(|_| v["type"] == "volume");
                if let Some(n) = nom.filter(|n| !volumes.iter().any(|v| v == n)) {
                    self.refuser(&s.nom, &format!("le volume « {n} » n'est pas déclaré"));
                }
            }
            let ses = s.corps.get("networks").and_then(Value::as_object);
            for nom in ses.into_iter().flat_map(Map::keys) {
                if nom != "default" && !reseaux.contains_key(nom) {
                    self.refuser(&s.nom, &format!("le réseau « {nom} » n'est pas déclaré"));
                }
            }
        }
    }

    /// Met les variables à leur place, partout.
    fn remplacer(&mut self, ou: &str, v: &mut Value) {
        match v {
            Value::String(t) => match self.variables(t) {
                Ok(lu) => *t = lu,
                Err(e) => self.refuser(ou, &e),
            },
            Value::Array(l) => l.iter_mut().for_each(|v| self.remplacer(ou, v)),
            Value::Object(o) => o.iter_mut().for_each(|(k, v)| self.remplacer(k, v)),
            _ => {}
        }
    }

    /// La valeur d'une variable ; un secret reste un nom.
    fn valeur(&self, nom: &str) -> Option<String> {
        if self.monde.secrets.iter().any(|s| s == nom) {
            return Some(format!("{}{nom}{}", SECRET.0, SECRET.1));
        }
        self.monde.variables.get(nom).cloned()
    }

    /// `$NOM`, `${NOM}`, `${NOM:-défaut}`, `${NOM-défaut}`, `${NOM:?raison}`,
    /// `${NOM:+autre}` et `$$`, comme Compose.
    fn variables(&self, texte: &str) -> Result<String, String> {
        let mut out = String::new();
        let mut reste = texte;
        while let Some((avant, apres)) = reste.split_once('$') {
            out.push_str(avant);
            if let Some(suite) = apres.strip_prefix('$') {
                out.push('$');
                reste = suite;
                continue;
            }
            let dedans = match apres.strip_prefix('{') {
                Some(d) => {
                    let fin = fermante(d).ok_or(format!("« {texte} » : il manque une accolade"))?;
                    reste = &d[fin + 1..];
                    &d[..fin]
                }
                None => {
                    let fin = apres.find(|c: char| !est_mot(c)).unwrap_or(apres.len());
                    reste = &apres[fin..];
                    &apres[..fin]
                }
            };
            let fin = dedans.find(|c: char| !est_mot(c)).unwrap_or(dedans.len());
            let (nom, suite) = dedans.split_at(fin);
            if nom.is_empty() || nom.starts_with(|c: char| c.is_ascii_digit()) {
                return Err(format!(
                    "« {texte} » : variable mal écrite (« $$ » pour un $)"
                ));
            }
            // Avec « : », une valeur vide compte comme absente.
            let (vide, suite) = match suite.strip_prefix(':') {
                Some(s) => (true, s),
                None => (false, suite),
            };
            let valeur = self.valeur(nom).filter(|v| !(vide && v.is_empty()));
            let mut signes = suite.chars();
            match (signes.next(), signes.as_str()) {
                (None, _) if !vide => out.push_str(&valeur.unwrap_or_default()),
                (Some('-'), defaut) => match valeur {
                    Some(v) => out.push_str(&v),
                    None => out.push_str(&self.variables(defaut)?),
                },
                (Some('+'), autre) if valeur.is_some() => out.push_str(&self.variables(autre)?),
                (Some('+'), _) => {}
                (Some('?'), raison) => match valeur {
                    Some(v) => out.push_str(&v),
                    None => {
                        return Err(format!(
                            "la variable « {nom} » manque (fichier .env, ou coffre) {raison}"
                        )
                        .trim_end()
                        .to_string());
                    }
                },
                _ => return Err(format!("« {texte} » : variable mal écrite")),
            }
        }
        out.push_str(reste);
        Ok(out)
    }

    fn service(&mut self, nom: &str, v: &Value) -> Option<Service> {
        let bon = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || "-_".contains(c);
        if nom.is_empty() || nom.len() > 40 || !nom.chars().all(bon) || nom == PASSERELLE {
            self.refuser(
                nom,
                "un service se nomme en minuscules sans accent, chiffres et tirets",
            );
            return None;
        }
        let Some(o) = v.as_object() else {
            self.refuser(nom, "le service est vide");
            return None;
        };
        // Un service d'un profil ne part que si on le demande.
        if o.get("profiles")
            .and_then(Value::as_array)
            .is_some_and(|p| !p.is_empty())
        {
            self.notes.push(format!(
                "{nom} : son profil n'est pas demandé, il ne part pas."
            ));
            return None;
        }
        let mut s = Service {
            nom: nom.into(),
            ports: Vec::new(),
            fabrique: false,
            image: None,
            corps: Map::new(),
        };
        let mut environnement = Map::new();
        // Le fichier d'abord : « environment » passe devant.
        if let Some(v) = o.get("env_file") {
            self.fichiers_env(nom, v, &mut environnement);
        }
        for (cle, v) in o {
            if v.is_null() {
                continue;
            }
            if cle != "environment" && cite_un_secret(v) {
                self.refuser(
                    nom,
                    &format!(
                        "un secret du coffre ne se met que dans « environment », pas dans « {cle} »"
                    ),
                );
                continue;
            }
            match cle.as_str() {
                "env_file" | "profiles" => {}
                "environment" => self.environnement(nom, v, &mut environnement),
                "image" => s.image = v.as_str().map(String::from),
                "build" => s.fabrique = self.fabriquer(nom, v, &mut s.corps),
                "ports" => s.ports = self.ports(nom, v),
                "volumes" => {
                    let montes = self.montages(nom, v);
                    s.corps.insert("volumes".into(), montes.into());
                }
                "networks" => {
                    let r = self.ses_reseaux(nom, v);
                    s.corps.insert("networks".into(), r.into());
                }
                "depends_on" => {
                    s.corps.insert("depends_on".into(), v.clone());
                }
                "extra_hosts" if !v.to_string().contains("host-gateway") => {
                    s.corps.insert("extra_hosts".into(), v.clone());
                }
                "extra_hosts" => self.refuser(nom, "« host-gateway » donne le réseau du PC"),
                "privileged" | "use_api_socket" if v == false => {}
                "network_mode" if v == "bridge" => {}
                "network_mode" if v == "none" => {
                    s.corps.insert(cle.clone(), v.clone());
                }
                "network_mode" if v == "host" => {
                    self.refuser(
                        nom,
                        "« network_mode: host » donne au conteneur le réseau du PC",
                    );
                }
                "security_opt" if sans_danger(v) => {}
                c if GARDEES.contains(&c) => {
                    s.corps.insert(cle.clone(), v.clone());
                }
                c if LAISSEES.contains(&c) => self.noter(nom, c),
                c if c.starts_with("x-") => {}
                c => self.refuser_cle(nom, c),
            }
        }
        // Une image commence rarement par une option, mais rien ne l'empêche.
        match &s.image {
            Some(i) if i.is_empty() || i.starts_with('-') || i.contains(char::is_whitespace) => {
                self.refuser(nom, &format!("« {i} » n'est pas un nom d'image"));
            }
            Some(i) => {
                s.corps.insert("image".into(), i.clone().into());
            }
            None if !s.fabrique => self.refuser(nom, "il manque « image » ou « build »"),
            None => {}
        }
        if !environnement.is_empty() {
            s.corps.insert("environment".into(), environnement.into());
        }
        Some(s)
    }

    /// Un chemin du fichier, vu du dossier du projet ; `None` s'il en sort.
    fn relatif(&self, chemin: &str) -> Option<String> {
        if chemin.starts_with(['/', '~']) || chemin.contains(['\0', '\\']) {
            return None;
        }
        let mut parties: Vec<&str> = self.base.split('/').filter(|p| !p.is_empty()).collect();
        for p in chemin.split('/') {
            match p {
                "" | "." => {}
                ".." => drop(parties.pop()?),
                p => parties.push(p),
            }
        }
        Some(parties.join("/"))
    }

    /// Le chemin réel d'un dossier ou d'un fichier du projet.
    fn du_projet(&mut self, ou: &str, chemin: &str) -> Option<String> {
        if chemin.contains("docker.sock") || chemin.contains("podman.sock") {
            self.refuser(ou, &format!("« {chemin} » {SOCKET}"));
            return None;
        }
        let trouve = match self.relatif(chemin) {
            None => Err("sort du dossier du projet".to_string()),
            Some(r) => (self.monde.chemin)(&r),
        };
        let trouve = trouve.and_then(|c| match marque_dans(&c) {
            true => Err("a un nom que Binome ne sait pas lire".into()),
            false => Ok(c),
        });
        match trouve {
            Ok(c) => Some(c),
            Err(e) => {
                self.refuser(ou, &format!("« {chemin} » {e}"));
                None
            }
        }
    }

    fn fichiers_env(&mut self, ou: &str, v: &Value, vers: &mut Map<String, Value>) {
        for f in liste(v) {
            let chemin = f.as_str().or(f["path"].as_str()).unwrap_or_default();
            let lu = match self.relatif(chemin) {
                None => Err("sort du dossier du projet".to_string()),
                Some(r) => (self.monde.texte)(&r),
            };
            match lu {
                Ok(t) if marque_dans(&t) => {
                    self.refuser(
                        ou,
                        &format!("« {chemin} » contient un caractère de contrôle interdit"),
                    );
                }
                Ok(t) => vers.extend(lire_env(&t).into_iter().map(|(k, v)| (k, v.into()))),
                Err(_) if f["required"] == false => {}
                Err(e) => self.refuser(ou, &format!("« {chemin} » {e}")),
            }
        }
    }

    /// `environment`, en liste ou en table. Une variable sans valeur vient du
    /// fichier `.env` ou du coffre, jamais du PC.
    fn environnement(&mut self, ou: &str, v: &Value, vers: &mut Map<String, Value>) {
        let mut poser = |nom: &str, valeur: Option<String>| match valeur.or(self.valeur(nom)) {
            Some(v) => drop(vers.insert(nom.into(), v.into())),
            None => drop(vers.remove(nom)),
        };
        match v {
            Value::Object(o) => o.iter().for_each(|(k, v)| poser(k, scalaire(v))),
            Value::Array(l) => {
                l.iter()
                    .filter_map(Value::as_str)
                    .for_each(|t| match t.split_once('=') {
                        Some((k, v)) => poser(k, Some(v.into())),
                        None => poser(t, None),
                    })
            }
            _ => self.refuser(ou, "des variables forment une liste ou une table"),
        }
    }

    /// « build » : un dossier du projet, et rien qui en sorte.
    fn fabriquer(&mut self, ou: &str, v: &Value, corps: &mut Map<String, Value>) -> bool {
        let mut b = Map::new();
        let vide = Map::new();
        let o = v.as_object().unwrap_or(&vide);
        let contexte = v.as_str().or(o.get("context").and_then(Value::as_str));
        if let Some(c) = self.du_projet(ou, contexte.unwrap_or(".")) {
            b.insert("context".into(), c.into());
        }
        for (cle, v) in o {
            match cle.as_str() {
                "context" => {}
                "dockerfile" => {
                    // Il part du contexte, comme dans Compose.
                    let f = v.as_str().unwrap_or_default();
                    let f = format!("{}/{f}", contexte.unwrap_or("."));
                    if let Some(f) = self.du_projet(ou, &f) {
                        b.insert("dockerfile".into(), f.into());
                    }
                }
                "args" => {
                    // Sans valeur, Compose la prendrait dans celles du PC.
                    let mut args = Map::new();
                    self.environnement(ou, v, &mut args);
                    let args = Value::Object(args);
                    if cite_un_secret(&args) {
                        self.refuser(ou, "un secret du coffre ne va pas dans une image");
                    }
                    b.insert("args".into(), args);
                }
                "target" | "shm_size" | "pull" | "no_cache" | "platforms" => {
                    b.insert(cle.clone(), v.clone());
                }
                "labels" | "tags" | "cache_from" | "cache_to" => self.noter(ou, cle),
                c => self.refuser(
                    ou,
                    &format!(
                        "« build.{c} » n'est pas permis : la fabrication ne sort pas du projet"
                    ),
                ),
            }
        }
        corps.insert("build".into(), b.into());
        true
    }

    fn ports(&mut self, ou: &str, v: &Value) -> Vec<Port> {
        let mut out = Vec::new();
        for p in liste(v) {
            let lu = match p {
                Value::Object(o) => {
                    let n = |c: &str| o.get(c).and_then(scalaire);
                    let tcp = n("protocol").is_none_or(|p| p == "tcp");
                    let cible = n("target").filter(|_| tcp);
                    cible.and_then(|c| port(n("published").as_deref(), &c))
                }
                p => scalaire(p).and_then(|t| {
                    let t = t.strip_suffix("/tcp").unwrap_or(&t).to_string();
                    let mut bouts = t.rsplitn(3, ':');
                    let cible = bouts.next()?;
                    port(bouts.next(), cible)
                }),
            };
            match lu {
                Some(p) => out.push(p),
                None => self.refuser(
                    ou,
                    &format!(
                        "le port {p} ne se lit pas : un port TCP à la fois, comme \"8080:80\""
                    ),
                ),
            }
        }
        out
    }

    fn montages(&mut self, ou: &str, v: &Value) -> Vec<Value> {
        let mut out = Vec::new();
        for m in liste(v) {
            match m {
                Value::Object(o) => out.extend(self.montage_long(ou, o)),
                m => out.extend(self.montage_court(ou, m.as_str().unwrap_or_default())),
            }
        }
        out
    }

    /// `source:cible:mode`, `source:cible` ou `cible`.
    fn montage_court(&mut self, ou: &str, texte: &str) -> Option<Value> {
        let bouts: Vec<&str> = texte.split(':').collect();
        let (source, cible, mode) = match bouts[..] {
            [cible] => return Some(json!({ "type": "volume", "target": cible })),
            [source, cible] => (source, cible, ""),
            [source, cible, mode] => (source, cible, mode),
            _ => {
                self.refuser(ou, &format!("le volume « {texte} » ne se lit pas"));
                return None;
            }
        };
        let connus = [
            "",
            "ro",
            "rw",
            "z",
            "Z",
            "cached",
            "delegated",
            "consistent",
        ];
        if let Some(m) = mode.split(',').find(|m| !connus.contains(m)) {
            self.refuser(ou, &format!("le mode « {m} » du volume « {texte} »"));
            return None;
        }
        let lecture = mode.split(',').any(|m| m == "ro");
        // Comme Compose : un chemin a un point, une barre ou un tilde.
        if source.starts_with(['.', '~']) || source.contains('/') {
            let source = self.du_projet(ou, source)?;
            return Some(
                json!({ "type": "bind", "source": source, "target": cible, "read_only": lecture }),
            );
        }
        Some(json!({ "type": "volume", "source": source, "target": cible, "read_only": lecture }))
    }

    fn montage_long(&mut self, ou: &str, o: &Map<String, Value>) -> Option<Value> {
        let mut m = Map::new();
        for (cle, v) in o {
            match cle.as_str() {
                "type" | "target" | "read_only" => drop(m.insert(cle.clone(), v.clone())),
                "source" => {}
                "tmpfs" | "consistency" => {}
                "bind"
                    if v.as_object()
                        .is_some_and(|b| b.keys().all(|c| c == "create_host_path")) => {}
                "volume"
                    if v.as_object()
                        .is_some_and(|b| b.keys().all(|c| c == "nocopy")) => {}
                c => {
                    self.refuser(ou, &format!("« volumes.{c} » n'est pas permis"));
                    return None;
                }
            }
        }
        let source = o.get("source").and_then(Value::as_str);
        match (o.get("type").and_then(Value::as_str), source) {
            (Some("bind"), Some(s)) => {
                m.insert("source".into(), self.du_projet(ou, s)?.into());
            }
            (Some("volume"), Some(s)) if !s.contains('/') => {
                m.insert("source".into(), s.into());
            }
            (Some("volume" | "tmpfs"), None) => {}
            _ => {
                self.refuser(
                    ou,
                    "un volume est de type « bind », « volume » ou « tmpfs »",
                );
                return None;
            }
        }
        Some(m.into())
    }

    /// Les réseaux d'un service : leurs noms, et les autres noms qu'il y porte.
    fn ses_reseaux(&mut self, ou: &str, v: &Value) -> Map<String, Value> {
        let mut out = Map::new();
        match v {
            Value::Array(l) => {
                let noms = l.iter().filter_map(Value::as_str);
                out.extend(noms.map(|n| (n.to_string(), json!({}))));
            }
            Value::Object(o) => {
                for (nom, r) in o {
                    let alias = r.get("aliases").cloned();
                    let r = alias.map_or(json!({}), |a| json!({ "aliases": a }));
                    out.insert(nom.clone(), r);
                }
            }
            _ => self.refuser(ou, "« networks » est une liste ou une table"),
        }
        out
    }

    fn volumes(&mut self, v: &Value) -> Vec<String> {
        let vide = Map::new();
        let tous = v.as_object().unwrap_or(&vide);
        for (nom, o) in tous {
            let ou = format!("volume « {nom} »");
            if nom == PROJET {
                self.refuser(&ou, "ce nom est pris par Binome");
            }
            for (cle, v) in o.as_object().unwrap_or(&vide) {
                match cle.as_str() {
                    "external" if v == false => {}
                    "driver" if v == "local" => {}
                    "labels" | "name" => self.noter(&ou, cle),
                    "external" => self.refuser(&ou, "« external » prend un volume d'ailleurs"),
                    "driver_opts" => {
                        self.refuser(&ou, "« driver_opts » peut monter un dossier du PC");
                    }
                    c => self.refuser_cle(&ou, c),
                }
            }
        }
        tous.keys().cloned().collect()
    }

    fn reseaux(&mut self, v: &Value) -> BTreeMap<String, bool> {
        let vide = Map::new();
        let mut out = BTreeMap::new();
        for (nom, o) in v.as_object().unwrap_or(&vide) {
            let ou = format!("réseau « {nom} »");
            let mut ferme = false;
            for (cle, v) in o.as_object().unwrap_or(&vide) {
                match cle.as_str() {
                    "internal" => ferme = v == true,
                    "external" if v == false => {}
                    "driver" if v == "bridge" => {}
                    "name" | "labels" | "ipam" | "attachable" | "enable_ipv6" => {
                        self.noter(&ou, cle);
                    }
                    "external" => self.refuser(&ou, "« external » prend un réseau d'ailleurs"),
                    "driver" => self.refuser(&ou, "seul « bridge » est permis"),
                    c => self.refuser_cle(&ou, c),
                }
            }
            out.insert(nom.clone(), ferme);
        }
        out
    }
}

/// `security_opt` qui ne fait que retirer des droits.
fn sans_danger(v: &Value) -> bool {
    let bon = |t: &Value| {
        let t = t.as_str().unwrap_or_default().replace('=', ":");
        t == "no-new-privileges" || t == "no-new-privileges:true"
    };
    v.as_array().is_some_and(|l| l.iter().all(bon))
}

fn est_mot(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// La place de l'accolade qui ferme, celles du dedans comptées.
fn fermante(texte: &str) -> Option<usize> {
    let mut ouvertes = 0;
    for (i, c) in texte.char_indices() {
        match c {
            '{' => ouvertes += 1,
            '}' if ouvertes == 0 => return Some(i),
            '}' => ouvertes -= 1,
            _ => {}
        }
    }
    None
}

/// Une valeur seule vaut une liste d'un élément.
fn liste(v: &Value) -> &[Value] {
    match v {
        Value::Array(l) => l,
        v => std::slice::from_ref(v),
    }
}

/// Un texte, un nombre ou un booléen, en texte.
fn scalaire(v: &Value) -> Option<String> {
    match v {
        Value::String(t) => Some(t.clone()),
        Value::Number(_) | Value::Bool(_) => Some(v.to_string()),
        _ => None,
    }
}

/// Un port du PC (facultatif) et celui du conteneur.
fn port(pc: Option<&str>, conteneur: &str) -> Option<Port> {
    let lire = |t: &str| t.parse::<u16>().ok().filter(|p| *p > 0);
    let pc = match pc {
        None | Some("") => None,
        Some(t) => Some(lire(t)?),
    };
    Some(Port {
        pc,
        conteneur: lire(conteneur)?,
    })
}

/// Un fichier `.env` : `NOM=valeur`, une par ligne, guillemets retirés.
pub fn lire_env(texte: &str) -> BTreeMap<String, String> {
    texte
        .lines()
        .map(str::trim)
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| {
            let l = l.strip_prefix("export ").unwrap_or(l);
            let (nom, v) = l.split_once('=')?;
            let nom = nom.trim();
            let v = v.trim();
            let cite = ['"', '\''].iter().find_map(|g| {
                let (dedans, _) = v.strip_prefix(*g)?.split_once(*g)?;
                Some(dedans)
            });
            // Sans guillemets, un commentaire finit la valeur.
            let v = cite.unwrap_or_else(|| v.split(" #").next().unwrap_or_default().trim_end());
            let bon = !nom.is_empty() && nom.chars().all(est_mot);
            bon.then(|| (nom.to_string(), v.to_string()))
        })
        .collect()
}

#[cfg(test)]
mod tests;
