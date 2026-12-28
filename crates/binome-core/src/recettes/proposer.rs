//! Des recettes d'après ce que contient le projet : justfile, Makefile,
//! `package.json`, `Cargo.toml`, Compose, un petit serveur Node ou Python, ou
//! une simple page HTML.

use std::collections::BTreeMap;

use binome_langue::{dire, texte, tr};
use serde_json::Value;

use super::{DEPLOYER, DONNEES, MONTRER, Outil, Recette, Recettes, Recharge, SERVICES};
use crate::compose;

/// Le nom d'une recette, et les noms courants des commandes qui lui vont, du
/// meilleur au moins bon.
const NOMS: [(&str, &[&str]); 7] = [
    ("lancer", &["lancer", "run"]),
    ("construire", &["construire", "build", "all"]),
    ("verifier", &["verifier", "check", "lint", "typecheck"]),
    ("tester", &["tester", "test"]),
    (MONTRER, &["montrer", "dev", "serve", "start"]),
    (DEPLOYER, &["deployer", "deploy", "release"]),
    (
        DONNEES,
        &["donnees", "db:reset", "db:seed", "reset-db", "seed"],
    ),
];
/// Où chercher l'interface web quand la racine n'en a pas.
const DOSSIERS_WEB: [&str; 6] = ["", "web", "frontend", "client", "ui", "app"];
/// Les bibliothèques Rust qui servent des pages.
const SERVEURS_RUST: [&str; 5] = ["axum", "actix-web", "rocket", "warp", "leptos_axum"];

/// Les bibliothèques qui ouvrent une fenêtre, et leurs paquets Debian.
const FENETRES_RUST: [(&str, &[&str]); 9] = [
    ("gtk4", &["libgtk-4-dev"]),
    ("gtk", &["libgtk-3-dev"]),
    ("sdl2", &["libsdl2-dev"]),
    ("eframe", FENETRE_GL),
    ("iced", FENETRE_GL),
    ("slint", FENETRE_GL),
    ("winit", FENETRE_GL),
    ("macroquad", FENETRE_GL),
    (
        "bevy",
        &[
            "libasound2-dev",
            "libudev-dev",
            "libwayland-dev",
            "libxkbcommon-x11-0",
            "mesa-vulkan-drivers",
        ],
    ),
];
/// OpenGL par le processeur, et ce que `winit` charge en marche.
const FENETRE_GL: &[&str] = &[
    "libgl1-mesa-dri",
    "libx11-xcb1",
    "libxcursor1",
    "libxi6",
    "libxkbcommon-x11-0",
    "libxrandr2",
];
const FENETRES_PYTHON: [(&str, &[&str]); 5] = [
    ("tkinter", &["python3-tk"]),
    ("pygame", &["python3-pygame"]),
    ("gi", &["gir1.2-gtk-3.0", "gir1.2-gtk-4.0", "python3-gi"]),
    ("PyQt5", &["python3-pyqt5"]),
    ("PySide2", &["python3-pyside2.qtwidgets"]),
];
const PROGRAMMES_PYTHON: [&str; 5] = ["main.py", "app.py", "jeu.py", "game.py", "__main__.py"];

/// Des logiciels Rust d'ailleurs, installés tels quels depuis crates.io (voir
/// `docs/rust.md` § 6) : version, ce qu'on leur demande, ce que cela montre.
const TRUNK: (&str, &str, &str) = (
    "0.22.3",
    "serve --address 127.0.0.1 --port $PORT",
    texte!("L'application Rust, compilée en WASM par Trunk."),
);
const MDBOOK: (&str, &str, &str) = (
    "0.5.4",
    "serve --hostname 127.0.0.1 --port $PORT",
    texte!("Le livre du projet, avec mdBook."),
);
/// Le livre, quand le projet montre déjà une application.
const LIVRE: &str = "livre";
/// La première fois, l'outil se compile.
const DELAI_INSTALLATION: u32 = 1800;

/// Les programmes qui servent souvent l'application, quand rien d'autre ne le dit.
const SERVEURS_NODE: [&str; 4] = ["server.js", "serveur.js", "app.js", "index.js"];
const SERVEURS_PYTHON: [&str; 4] = ["app.py", "main.py", "server.py", "serveur.py"];

/// Les recettes proposées ; `lire` rend le texte d'un fichier du projet, par
/// son chemin relatif. Vide si rien n'est reconnu.
pub fn proposer(lire: impl Fn(&str) -> Option<String>) -> Recettes {
    let mut p = Proposition::default();
    let premier = |noms: &[&str]| noms.iter().find_map(|n| lire(n));
    if let Some(t) = premier(&["justfile", "Justfile", ".justfile"]) {
        p.cibles("just", &t);
        p.outil(Outil::Just);
    }
    if let Some(t) = premier(&["Makefile", "makefile", "GNUmakefile"]) {
        p.cibles("make", &t);
        p.outil(Outil::C);
    }
    let paquet = DOSSIERS_WEB.iter().find_map(|d| {
        let texte = lire(&joindre(d, "package.json"))?;
        Some((*d, serde_json::from_str::<Value>(&texte).ok()?))
    });
    if let Some((dossier, paquet)) = &paquet {
        let verrou = |f: &str| lire(&joindre(dossier, f)).is_some();
        p.npm(dossier, paquet, verrou);
    }
    if let Some(t) = lire("Cargo.toml") {
        p.cargo(&t, lire("src/main.rs").is_some());
    }
    if let Some(fichier) = compose::FICHIERS.iter().find(|f| lire(f).is_some()) {
        let r = Recette {
            compose: fichier.to_string(),
            serveur: true,
            // Refabriquer une image à chaque enregistrement serait trop long.
            recharge: Recharge::Main,
            ..recette("", tr!("Les conteneurs du projet, lancés par Binome."))
        };
        p.ajouter(SERVICES, r);
    }
    let page = lire("index.html");
    // Trunk marque ses liens dans la page : la servir telle quelle ne
    // montrerait rien.
    if premier(&["Trunk.toml"]).is_some()
        || page.as_deref().is_some_and(|t| t.contains("data-trunk"))
    {
        p.installe("trunk", MONTRER, &TRUNK);
    }
    if lire("book.toml").is_some() {
        let nom = if p.0.recettes.contains_key(MONTRER) {
            LIVRE
        } else {
            MONTRER
        };
        p.installe("mdbook", nom, &MDBOOK);
    }
    if !p.0.recettes.contains_key(MONTRER) {
        p.programme(&lire);
    }
    if !p.0.recettes.contains_key(MONTRER) {
        p.fenetre(&lire);
    }
    if page.is_some() {
        p.ajouter(
            MONTRER,
            Recette {
                serveur: true,
                ..recette(
                    "python3 -m http.server $PORT --bind 127.0.0.1",
                    tr!("Sert les pages du dossier."),
                )
            },
        );
    }
    // Rien d'autre à montrer : ce sont les services que l'on regarde.
    let recettes = &mut p.0.recettes;
    if !recettes.contains_key(MONTRER)
        && let Some(r) = recettes.remove(SERVICES)
    {
        recettes.insert(MONTRER.into(), r);
    }
    p.0
}

fn joindre(dossier: &str, fichier: &str) -> String {
    if dossier.is_empty() {
        fichier.into()
    } else {
        format!("{dossier}/{fichier}")
    }
}

fn recette(commande: &str, description: &str) -> Recette {
    Recette {
        description: description.into(),
        ..Recette::nouvelle(commande)
    }
}

struct Proposition(Recettes);

impl Default for Proposition {
    fn default() -> Self {
        Proposition(Recettes::vides())
    }
}

impl Proposition {
    /// La première proposition garde le nom : justfile et Makefile, écrits
    /// par l'humain, passent avant ce qu'on devine.
    fn ajouter(&mut self, nom: &str, r: Recette) {
        self.0.recettes.entry(nom.into()).or_insert(r);
    }

    fn outil(&mut self, o: Outil) {
        if !self.0.outils.contains(&o) {
            self.0.outils.push(o);
        }
    }

    /// Les cibles d'un justfile ou d'un Makefile.
    fn cibles(&mut self, programme: &str, texte: &str) {
        let cibles: Vec<&str> = texte.lines().filter_map(cible).collect();
        for (nom, voulus) in NOMS {
            if let Some(c) = voulus.iter().find(|v| cibles.contains(v)) {
                let r = Recette {
                    serveur: nom == MONTRER,
                    ..recette(&format!("{programme} {c}"), "")
                };
                self.ajouter(nom, r);
            }
        }
    }

    fn npm(&mut self, dossier: &str, paquet: &Value, verrou: impl Fn(&str) -> bool) {
        let gestionnaire = if verrou("pnpm-lock.yaml") {
            "corepack pnpm"
        } else if verrou("yarn.lock") {
            "corepack yarn"
        } else {
            "npm"
        };
        let vide = Default::default();
        let scripts = paquet["scripts"].as_object().unwrap_or(&vide);
        // `npm run x -- --port` : les deux tirets ne servent qu'à npm.
        let separe = if gestionnaire == "npm" { " --" } else { "" };
        for (nom, voulus) in NOMS {
            let Some((script, corps)) = voulus
                .iter()
                .find_map(|v| Some((v, scripts.get(*v)?.as_str()?)))
            else {
                continue;
            };
            let (options, recharge) = if nom == MONTRER {
                serveur_web(corps)
            } else {
                ("", Recharge::Relance)
            };
            let options = if options.is_empty() {
                String::new()
            } else {
                format!("{separe} {options}")
            };
            let commande = format!(
                "[ -d node_modules ] || {gestionnaire} install && {gestionnaire} run {script}{options}"
            );
            let r = Recette {
                dossier: dossier.into(),
                serveur: nom == MONTRER,
                recharge,
                ..recette(&commande, corps)
            };
            self.ajouter(nom, r);
        }
    }

    /// Un serveur écrit en Rust, installé la première fois et gardé ensuite.
    fn installe(
        &mut self,
        outil: &str,
        nom: &str,
        (version, suite, description): &(&str, &str, &'static str),
    ) {
        self.outil(Outil::Rust);
        let commande = format!(
            "export PATH=\"$HOME/.cargo/bin:$PATH\"; command -v {outil} >/dev/null || cargo install {outil} --version {version} --locked && exec {outil} {suite}"
        );
        let r = Recette {
            serveur: true,
            delai: DELAI_INSTALLATION,
            recharge: Recharge::Chaud,
            ..recette(&commande, dire(description))
        };
        self.ajouter(nom, r);
    }

    /// Un petit serveur Node ou Python, reconnu à ce qu'il contient.
    fn programme(&mut self, lire: impl Fn(&str) -> Option<String>) {
        let cherche = |noms: &[&'static str], signes: &[&str]| {
            noms.iter().find_map(|n| {
                let code = lire(n)?;
                signes
                    .iter()
                    .any(|s| code.contains(s))
                    .then_some((*n, code))
            })
        };
        let mut servir = |commande: String, description: &str, port| {
            let r = Recette {
                serveur: true,
                port,
                ..recette(&commande, description)
            };
            self.ajouter(MONTRER, r);
        };
        if let Some((nom, code)) = cherche(&SERVEURS_NODE, &["listen("]) {
            let avant = if lire("package.json").is_some_and(|p| p.contains("\"dependencies\"")) {
                "[ -d node_modules ] || npm install && "
            } else {
                ""
            };
            let commande = format!("{avant}exec node {nom}");
            return servir(
                commande,
                tr!("Le serveur Node du projet."),
                port_fixe(&code),
            );
        }
        let dependances = |seule: &'static str| {
            if lire("requirements.txt").is_some() {
                "-r requirements.txt"
            } else {
                seule
            }
        };
        if lire("manage.py").is_some() {
            let suite = "python manage.py runserver --noreload 127.0.0.1:$PORT";
            let commande = python("django-admin", dependances("django"), suite);
            return servir(commande, tr!("L'application Django."), None);
        }
        let Some((nom, code)) = cherche(&SERVEURS_PYTHON, &["Flask(", "FastAPI(", "PORT"]) else {
            return;
        };
        let module = nom.trim_end_matches(".py");
        let (commande, description) = if code.contains("Flask(") {
            let suite = format!("flask --app {module} run --host 127.0.0.1 --port $PORT");
            (
                python("flask", dependances("flask"), &suite),
                tr!("L'application Flask."),
            )
        } else if code.contains("FastAPI(") {
            let suite = format!("uvicorn {module}:app --host 127.0.0.1 --port $PORT");
            let paquets = dependances("fastapi uvicorn");
            (
                python("uvicorn", paquets, &suite),
                tr!("L'application FastAPI."),
            )
        } else {
            (
                format!("exec python3 {nom}"),
                tr!("Le serveur Python du projet."),
            )
        };
        servir(commande, description, None);
    }

    /// Une application à fenêtre, reconnue à la bibliothèque qu'elle utilise.
    fn fenetre(&mut self, lire: impl Fn(&str) -> Option<String>) {
        let mut ouvrir = |commande: String, paquets: &[&str], description: &str| {
            self.0.paquets.extend(paquets.iter().map(|p| p.to_string()));
            self.0.paquets.sort();
            self.0.paquets.dedup();
            let r = Recette {
                ecran: true,
                serveur: true,
                ..recette(&commande, description)
            };
            self.ajouter(MONTRER, r);
        };
        if let Some(t) = lire("Cargo.toml").filter(|_| lire("src/main.rs").is_some())
            && let Some((_, paquets)) = FENETRES_RUST.iter().find(|(n, _)| depend_de(&t, n))
        {
            return ouvrir("cargo run".into(), paquets, tr!("La fenêtre du programme."));
        }
        for nom in PROGRAMMES_PYTHON {
            let Some(code) = lire(nom) else { continue };
            let importe = |n: &str| {
                code.lines().map(str::trim).any(|l| {
                    let mut mots = l.split([' ', '.', ',']);
                    matches!(mots.next(), Some("import" | "from")) && mots.next() == Some(n)
                })
            };
            if let Some((_, paquets)) = FENETRES_PYTHON.iter().find(|(n, _)| importe(n)) {
                // Le Python du système voit les paquets Debian.
                let commande = format!("exec /usr/bin/python3 {nom}");
                return ouvrir(commande, paquets, tr!("La fenêtre du programme."));
            }
        }
    }

    fn cargo(&mut self, texte: &str, programme: bool) {
        self.outil(Outil::Rust);
        // À côté d'une interface web, les recettes Rust gardent leur nom propre.
        let suffixe = |p: &Self, nom: &str| {
            if p.0.recettes.contains_key(nom) {
                format!("{nom}-rust")
            } else {
                nom.to_string()
            }
        };
        let mut recettes: BTreeMap<&str, Recette> = BTreeMap::from([
            (
                "construire",
                recette("cargo build", tr!("Compile le projet Rust.")),
            ),
            (
                "verifier",
                recette(
                    "cargo fmt --check && cargo clippy --all-targets -- -D warnings",
                    tr!("Mise en forme et analyse du code Rust."),
                ),
            ),
            ("tester", recette("cargo test", tr!("Les tests Rust."))),
        ]);
        if programme {
            recettes.insert("lancer", recette("cargo run", tr!("Lance le programme.")));
            if SERVEURS_RUST.iter().any(|n| depend_de(texte, n)) {
                let r = Recette {
                    serveur: true,
                    ..recette(
                        "cargo run",
                        tr!("L'application doit écouter le port $PORT."),
                    )
                };
                recettes.insert(MONTRER, r);
            }
        }
        for (nom, r) in recettes {
            let nom = suffixe(self, nom);
            self.ajouter(&nom, r);
        }
    }
}

/// Une ligne de `Cargo.toml` nomme-t-elle cette dépendance ?
fn depend_de(cargo: &str, nom: &str) -> bool {
    cargo
        .lines()
        .any(|l| l.split(['=', '.']).next().unwrap_or("").trim() == nom)
}

/// Le port que l'application écoute quoi qu'on lui dise (`listen(3000`) ;
/// `None` si elle lit `PORT`, ou si on ne sait pas.
fn port_fixe(code: &str) -> Option<u16> {
    if code.contains("PORT") {
        return None;
    }
    let suite = code.split_once("listen(")?.1;
    let chiffres: String = suite.chars().take_while(char::is_ascii_digit).collect();
    chiffres.parse().ok().filter(|p| *p > 0)
}

/// Prépare un environnement Python où l'outil `outil` existe.
fn python(outil: &str, dependances: &str, suite: &str) -> String {
    format!(
        "[ -x .venv/bin/{outil} ] || {{ python3 -m venv .venv && .venv/bin/pip install {dependances}; }} && exec .venv/bin/{suite}"
    )
}

/// Le nom de la cible que définit une ligne de justfile ou de Makefile.
fn cible(ligne: &str) -> Option<&str> {
    let (tete, reste) = ligne.split_once(':')?;
    // `x := 1` est une variable, une ligne en retrait une commande.
    if reste.starts_with('=') || ligne.starts_with([' ', '\t', '#']) {
        return None;
    }
    tete.trim_start_matches('@').split_whitespace().next()
}

/// Les options qui font écouter `$PORT` à un serveur de développement, et sa
/// façon de recharger.
fn serveur_web(script: &str) -> (&'static str, Recharge) {
    let mots: Vec<&str> = script.split_whitespace().collect();
    if mots.contains(&"vite") {
        (
            "--host 127.0.0.1 --port $PORT --strictPort",
            Recharge::Chaud,
        )
    } else if mots.contains(&"next") {
        ("-H 127.0.0.1 -p $PORT", Recharge::Chaud)
    } else if mots.contains(&"astro") {
        ("--host 127.0.0.1 --port $PORT", Recharge::Chaud)
    } else if mots.contains(&"nuxt") || mots.starts_with(&["ng", "serve"]) {
        ("--port $PORT", Recharge::Chaud)
    } else if mots.contains(&"react-scripts") {
        // Il lit PORT lui-même.
        ("", Recharge::Chaud)
    } else {
        ("", Recharge::Relance)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn a_target_is_neither_a_variable_nor_a_command() {
        assert_eq!(cible("tester:"), Some("tester"));
        assert_eq!(cible("@tester arg: autre"), Some("tester"));
        for ligne in ["x := 1", "  a: b", "\ta: b", "# a: b", "sans", ":"] {
            assert_eq!(cible(ligne), None, "{ligne}");
        }
    }

    fn projet(fichiers: &[(&str, &str)]) -> Recettes {
        let f: HashMap<String, String> = fichiers
            .iter()
            .map(|(n, t)| (n.to_string(), t.to_string()))
            .collect();
        let r = proposer(|n| f.get(n).cloned());
        // Ce qu'on propose se relit.
        assert_eq!(Recettes::lire(&r.json()).unwrap().recettes, r.recettes);
        r
    }

    fn commandes(r: &Recettes) -> Vec<(&str, &str)> {
        r.recettes
            .iter()
            .map(|(n, r)| (n.as_str(), r.commande.as_str()))
            .collect()
    }

    #[test]
    fn an_unknown_project_has_no_proposal() {
        let r = projet(&[("README.md", "")]);
        assert!(r.recettes.is_empty() && r.outils.is_empty());
    }

    #[test]
    fn npm_scripts_become_recipes() {
        let r = projet(&[(
            "package.json",
            r#"{"scripts":{"dev":"vite","build":"vite build","lint":"eslint .","typecheck":"tsc","test":"vitest run"}}"#,
        )]);
        let npm = |s: &str| format!("[ -d node_modules ] || npm install && npm run {s}");
        assert_eq!(
            commandes(&r),
            [
                ("construire", &*npm("build")),
                (
                    "montrer",
                    &*npm("dev -- --host 127.0.0.1 --port $PORT --strictPort")
                ),
                ("tester", &*npm("test")),
                ("verifier", &*npm("lint")),
            ]
        );
        let m = &r.recettes[MONTRER];
        assert!(m.serveur && !r.recettes["tester"].serveur);
        assert_eq!(
            (m.recharge, m.description.as_str()),
            (Recharge::Chaud, "vite")
        );
        assert_eq!(r.recettes["construire"].recharge, Recharge::Relance);
    }

    #[test]
    fn each_package_manager_and_server_has_its_options() {
        let montrer = |verrou: &str, dev: &str| {
            let p = format!(r#"{{"scripts":{{"dev":"{dev}"}}}}"#);
            projet(&[("web/package.json", &p), (verrou, "")]).recettes[MONTRER].clone()
        };
        let m = montrer("web/pnpm-lock.yaml", "next dev");
        assert_eq!(m.dossier, "web");
        assert_eq!(
            m.commande,
            "[ -d node_modules ] || corepack pnpm install && corepack pnpm run dev -H 127.0.0.1 -p $PORT"
        );
        assert_eq!(m.recharge, Recharge::Chaud);
        let m = montrer("web/yarn.lock", "node serveur.js");
        assert_eq!(
            m.commande,
            "[ -d node_modules ] || corepack yarn install && corepack yarn run dev"
        );
        assert_eq!(m.recharge, Recharge::Relance);
        for (dev, fin) in [
            ("nuxt dev", "npm run dev -- --port $PORT"),
            ("ng serve", "npm run dev -- --port $PORT"),
            ("react-scripts start", "npm run dev"),
        ] {
            let m = montrer("x", dev);
            assert!(m.commande.ends_with(fin), "{}", m.commande);
            assert_eq!(m.recharge, Recharge::Chaud, "{dev}");
        }
        let m = montrer("x", "astro dev");
        assert!(
            m.commande
                .ends_with("npm run dev -- --host 127.0.0.1 --port $PORT")
        );
        assert_eq!(m.recharge, Recharge::Chaud);
    }

    #[test]
    fn a_rust_project_next_to_a_web_interface() {
        let r = projet(&[
            ("Cargo.toml", "[dependencies]\naxum = \"0.8\"\n"),
            ("src/main.rs", ""),
        ]);
        assert_eq!(
            commandes(&r),
            [
                ("construire", "cargo build"),
                ("lancer", "cargo run"),
                ("montrer", "cargo run"),
                ("tester", "cargo test"),
                (
                    "verifier",
                    "cargo fmt --check && cargo clippy --all-targets -- -D warnings"
                ),
            ]
        );
        assert!(r.recettes[MONTRER].serveur && !r.recettes["lancer"].serveur);
        assert_eq!(r.outils, [Outil::Rust]);
        // Sans serveur connu, ou sans programme : pas d'aperçu deviné.
        let r = projet(&[("Cargo.toml", "axum-extra = 1"), ("src/main.rs", "")]);
        assert!(!r.recettes.contains_key(MONTRER) && r.recettes.contains_key("lancer"));
        let r = projet(&[("Cargo.toml", "axum.workspace = true")]);
        assert_eq!(r.recettes.len(), 3);
        let r = projet(&[
            ("Cargo.toml", ""),
            ("web/package.json", r#"{"scripts":{"build":"tsc"}}"#),
        ]);
        let noms: Vec<&str> = r.recettes.keys().map(String::as_str).collect();
        assert_eq!(
            noms,
            ["construire", "construire-rust", "tester", "verifier"]
        );
    }

    #[test]
    fn known_rust_tools_are_installed_once_then_serve() {
        let dit = |outil: &str, version: &str, suite: &str| {
            format!(
                "export PATH=\"$HOME/.cargo/bin:$PATH\"; command -v {outil} >/dev/null || cargo install {outil} --version {version} --locked && exec {outil} {suite}"
            )
        };
        let livre = dit("mdbook", "0.5.4", "serve --hostname 127.0.0.1 --port $PORT");
        let r = projet(&[("book.toml", "")]);
        assert_eq!(commandes(&r), [("montrer", &*livre)]);
        assert_eq!(r.outils, [Outil::Rust]);
        let m = &r.recettes[MONTRER];
        assert!(m.serveur);
        assert_eq!((m.recharge, m.delai), (Recharge::Chaud, 1800));
        // L'application passe devant son livre.
        let r = projet(&[("book.toml", ""), ("Makefile", "dev:\n")]);
        assert_eq!(commandes(&r), [("livre", &*livre), ("montrer", "make dev")]);
        let trunk = dit("trunk", "0.22.3", "serve --address 127.0.0.1 --port $PORT");
        for fichiers in [
            [("Trunk.toml", ""), ("Cargo.toml", "")],
            [
                ("index.html", "<link data-trunk rel=\"rust\">"),
                ("Cargo.toml", ""),
            ],
        ] {
            assert_eq!(projet(&fichiers).recettes[MONTRER].commande, trunk);
        }
        let r = projet(&[("index.html", "<p>")]);
        assert!(r.recettes[MONTRER].commande.starts_with("python3"));
    }

    #[test]
    fn a_justfile_or_a_makefile_comes_first() {
        let r = projet(&[
            (
                "justfile",
                "port := '1'\n# dev: rien\n@build arg='x': deps\n  cargo build\ndev:\n  a\n",
            ),
            (
                "Makefile",
                "CC := gcc\nall: x\n\tgcc a.c\ntest check:\n\t./t\ndeploy:\n\tx\n",
            ),
            (
                "package.json",
                r#"{"scripts":{"build":"x","test":"y","start":"z"}}"#,
            ),
        ]);
        assert_eq!(
            commandes(&r),
            [
                ("construire", "just build"),
                ("deployer", "make deploy"),
                ("montrer", "just dev"),
                ("tester", "make test"),
            ]
        );
        assert!(r.recettes[MONTRER].serveur && !r.recettes["tester"].serveur);
        assert_eq!(r.outils, [Outil::Just, Outil::C]);
    }

    #[test]
    fn a_small_server_is_recognised_by_what_it_contains() {
        let montrer = |fichiers: &[(&str, &str)]| {
            let r = projet(fichiers).recettes.remove(MONTRER)?;
            assert!(r.serveur);
            Some((r.commande, r.port))
        };
        let vu = |c: &str, p: Option<u16>| Some((c.to_string(), p));
        let node = "http.createServer(f).listen(process.env.PORT)";
        assert_eq!(
            montrer(&[("server.js", node), ("index.html", "")]),
            vu("exec node server.js", None),
            "le serveur passe avant la page"
        );
        // Un port écrit en dur devient celui de la recette.
        assert_eq!(
            montrer(&[("app.js", "x.listen(3000, f)")]),
            vu("exec node app.js", Some(3000))
        );
        assert_eq!(
            montrer(&[("app.js", "x.listen(p)")]),
            vu("exec node app.js", None)
        );
        assert_eq!(montrer(&[("app.js", "console.log(1)")]), None);
        assert_eq!(
            montrer(&[
                ("index.js", node),
                ("package.json", r#"{"dependencies":{"express":"5"}}"#)
            ]),
            vu(
                "[ -d node_modules ] || npm install && exec node index.js",
                None
            )
        );
        // Un script du projet passe avant.
        assert_eq!(
            montrer(&[
                ("index.js", node),
                ("package.json", r#"{"scripts":{"start":"node ."}}"#)
            ]),
            vu("[ -d node_modules ] || npm install && npm run start", None)
        );
        assert_eq!(
            montrer(&[("app.py", "app = Flask(__name__)")]),
            vu(
                "[ -x .venv/bin/flask ] || { python3 -m venv .venv && .venv/bin/pip install flask; } && exec .venv/bin/flask --app app run --host 127.0.0.1 --port $PORT",
                None
            )
        );
        assert_eq!(
            montrer(&[("main.py", "app = FastAPI()"), ("requirements.txt", "")]),
            vu(
                "[ -x .venv/bin/uvicorn ] || { python3 -m venv .venv && .venv/bin/pip install -r requirements.txt; } && exec .venv/bin/uvicorn main:app --host 127.0.0.1 --port $PORT",
                None
            )
        );
        assert_eq!(
            montrer(&[("manage.py", "")]),
            vu(
                "[ -x .venv/bin/django-admin ] || { python3 -m venv .venv && .venv/bin/pip install django; } && exec .venv/bin/python manage.py runserver --noreload 127.0.0.1:$PORT",
                None
            )
        );
        assert_eq!(
            montrer(&[("server.py", "int(os.environ['PORT'])")]),
            vu("exec python3 server.py", None)
        );
        assert_eq!(montrer(&[("main.py", "print(1)")]), None);
    }

    #[test]
    fn a_hard_coded_port_is_read_in_the_code() {
        assert_eq!(port_fixe("a.listen(8080)"), Some(8080));
        assert_eq!(port_fixe("a.listen(process.env.PORT || 3000)"), None);
        assert_eq!(port_fixe("a.listen(3000) // PORT"), None);
        assert_eq!(port_fixe("a.listen(0)"), None);
        assert_eq!(port_fixe("rien"), None);
    }

    #[test]
    fn a_page_or_services_alone() {
        let r = projet(&[("index.html", ""), ("compose.yaml", "")]);
        assert_eq!(
            commandes(&r),
            [
                ("montrer", "python3 -m http.server $PORT --bind 127.0.0.1"),
                ("services", ""),
            ]
        );
        let s = &r.recettes[SERVICES];
        assert_eq!(
            (s.compose.as_str(), s.recharge),
            ("compose.yaml", Recharge::Main)
        );
        assert!(
            Recettes::lire(&r.json()).is_ok(),
            "ce qui est proposé se relit"
        );
        assert!(r.recettes[MONTRER].serveur);
    }

    #[test]
    fn a_program_with_a_window_shows_its_screen() {
        for (fichiers, commande, paquet) in [
            (
                &[
                    ("Cargo.toml", "[dependencies]\neframe = \"1\""),
                    ("src/main.rs", ""),
                ][..],
                "cargo run",
                "libgl1-mesa-dri",
            ),
            (
                &[("jeu.py", "import sys\nimport pygame, os")],
                "exec /usr/bin/python3 jeu.py",
                "python3-pygame",
            ),
            (
                &[("main.py", "from tkinter import ttk")],
                "exec /usr/bin/python3 main.py",
                "python3-tk",
            ),
        ] {
            let r = projet(fichiers);
            let m = &r.recettes[MONTRER];
            assert_eq!(m.commande, commande);
            assert!(m.ecran && m.serveur && m.port.is_none());
            assert!(r.paquets.iter().any(|p| p == paquet), "{:?}", r.paquets);
            assert!(Recettes::lire(&r.json()).is_ok());
        }
        // Un simple mot dans le code ne suffit pas, ni une bibliothèque sans programme.
        let rien = projet(&[("main.py", "# import tkinter\nprint('gi')")]);
        assert!(!rien.recettes.contains_key(MONTRER));
        let rien = projet(&[("Cargo.toml", "gtk4 = \"1\"")]);
        assert!(!rien.recettes.contains_key(MONTRER));
    }

    #[test]
    fn a_seed_command_resets_the_trial_data() {
        let r = projet(&[("package.json", r#"{"scripts":{"db:reset":"x","seed":"y"}}"#)]);
        assert!(r.recettes[DONNEES].commande.ends_with("npm run db:reset"));
    }
}
