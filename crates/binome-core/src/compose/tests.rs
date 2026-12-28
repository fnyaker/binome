use super::*;

fn chemin(c: &str) -> Result<String, String> {
    match c {
        "lien" => Err("mène hors du projet".into()),
        "etrange" => Ok("a\u{1}HOME\u{2}".into()),
        c => Ok(c.into()),
    }
}

fn texte(c: &str) -> Result<String, String> {
    match c {
        "marque.env" => Ok("A=\u{1}HOME\u{2}".into()),
        "web/a.env" => Ok("A=1\nB='x y' \n".into()),
        _ => Err("n'existe pas".into()),
    }
}

fn dans(fichier: &str, t: &str) -> Result<Compose, Vec<String>> {
    let variables = lire_env("PORT=8080\nVIDE=\nTAG=16");
    let monde = Monde {
        variables: &variables,
        secrets: &["CLE".to_string()],
        chemin: &chemin,
        texte: &texte,
    };
    Compose::lire(fichier, t, &monde)
}

fn lire(t: &str) -> Result<Compose, Vec<String>> {
    dans("compose.yaml", t)
}

/// Un seul service `web`, avec ces lignes en plus.
fn web(lignes: &str) -> Result<Compose, Vec<String>> {
    let l: String = lignes.lines().map(|l| format!("    {l}\n")).collect();
    lire(&format!("services:\n  web:\n    image: nginx\n{l}"))
}

fn corps(c: &Compose) -> Value {
    let mut v = json!(c.services[0].corps);
    ecrire(&mut v);
    v
}

fn cadre<'a>() -> Cadre<'a> {
    Cadre {
        nom: "b-x",
        etiquette: ("fr.binome.projet", "x"),
        ferme: true,
        cpus: Some("2"),
        memoire: Some("512m"),
        securite: &["no-new-privileges:true"],
        projet: ("/p", "b-projet-1"),
        copie: "/c",
        passerelle: ("binome-recettes:1", "/tmp/s"),
        sockets: "/run/binome",
        montre: Some(("web", 80, "app.sock")),
    }
}

#[test]
fn a_plain_file_becomes_what_binome_runs() {
    let c = lire(
        "x-commun: &commun\n  init: true\nservices:\n  web:\n    <<: *commun\n    build: .\n    ports: [\"8080:80\"]\n    environment: { CLE: null, PRIX: \"5$$\", N: 3 }\n    depends_on: [db]\n    volumes: [\"./data:/data:ro\", \"base:/var\"]\n    restart: always\n  db:\n    image: postgres:${TAG}\n    networks: [dedans]\n    environment: [\"A=b=c\", RIEN]\nvolumes: { base: }\nnetworks: { dedans: { internal: true } }\n",
    )
    .unwrap();
    assert_eq!(c.resume(), "web (fabriqué ici), db (postgres:16)");
    assert_eq!(c.notes, ["web : « restart » est laissé de côté."]);
    assert_eq!(c.publies(), [(8080, "web-80.sock".to_string())]);
    let v = c.composition(&cadre());
    assert_eq!(
        v["services"]["web"],
        json!({
            "init": true, "build": { "context": "/c/" }, "depends_on": ["db"],
            "environment": { "CLE": "${CLE}", "PRIX": "5$$", "N": "3" },
            "volumes": [
                { "type": "volume", "source": "binome-projet", "target": "/data", "read_only": true,
                  "volume": { "subpath": "data", "nocopy": true } },
                { "type": "volume", "source": "base", "target": "/var", "read_only": false }
            ],
            "container_name": "b-x-web", "labels": { "fr.binome.projet": "x" }, "restart": "no",
            "cpus": "2", "mem_limit": "512m", "security_opt": ["no-new-privileges:true"],
        })
    );
    assert_eq!(v["services"]["db"]["environment"], json!({ "A": "b=c" }));
    assert_eq!(v["services"]["db"]["networks"], json!({ "dedans": {} }));
    let p = &v["services"][PASSERELLE];
    assert_eq!(
        p["environment"]["BINOME_ENTREES"],
        "web:80=/run/binome/app.sock,web:80=/run/binome/web-80.sock"
    );
    assert_eq!(p["container_name"], "b-x-binome-passerelle");
    assert_eq!(p["networks"], json!(["dedans", "default"]));
    assert_eq!(p["volumes"][0]["source"], "/tmp/s");
    assert_eq!(v["networks"]["default"]["internal"], true);
    assert_eq!(v["volumes"]["base"]["labels"]["fr.binome.projet"], "x");
    assert_eq!(
        v["volumes"]["binome-projet"],
        json!({ "name": "b-projet-1", "driver": "local",
                "driver_opts": { "type": "none", "o": "bind", "device": "/p" } })
    );
    // Aucun port n'est ouvert par le moteur de conteneurs.
    assert!(!v.to_string().contains("\"ports\""));

    let ouvert = Cadre {
        ferme: false,
        cpus: None,
        memoire: None,
        montre: None,
        ..cadre()
    };
    let v = c.composition(&ouvert);
    assert_eq!(v["networks"]["default"]["internal"], false);
    assert_eq!(
        v["networks"]["dedans"]["internal"], true,
        "fermé de lui-même"
    );
    assert!(v["services"]["web"].get("cpus").is_none());
    assert!(v["services"]["web"].get("mem_limit").is_none());
}

#[test]
fn what_leaves_the_containers_is_refused_with_its_reason() {
    for (lignes, attendu) in [
        ("privileged: true", "tous les droits sur le PC"),
        ("network_mode: host", "le réseau du PC"),
        ("network_mode: service:db", "sort le conteneur du réseau"),
        ("pid: host", "l'intérieur du PC"),
        ("ipc: host", "l'intérieur du PC"),
        ("userns_mode: host", "l'intérieur du PC"),
        ("cgroup_parent: x", "l'intérieur du PC"),
        (
            "cap_add: [SYS_ADMIN]",
            "« cap_add » ajoute au conteneur des droits",
        ),
        (
            "security_opt: [\"seccomp:unconfined\"]",
            "« security_opt » ajoute",
        ),
        ("sysctls: { a: 1 }", "« sysctls » ajoute"),
        ("devices: [\"/dev/kvm\"]", "un appareil du PC"),
        ("gpus: all", "un appareil du PC"),
        ("runtime: x", "un appareil du PC"),
        ("volumes_from: [db]", "les dossiers d'un autre conteneur"),
        ("use_api_socket: true", "le moteur de conteneurs du PC"),
        ("extends: { file: x.yaml }", "lit un autre fichier"),
        ("secrets: [a]", "le coffre de Binome"),
        (
            "extra_hosts: [\"pc:host-gateway\"]",
            "« host-gateway » donne le réseau",
        ),
        ("inconnue: 1", "« inconnue » n'est pas connu de Binome"),
        (
            "volumes: [\"/etc:/x\"]",
            "« /etc » sort du dossier du projet",
        ),
        ("volumes: [\"~/x:/x\"]", "« ~/x » sort du dossier"),
        ("volumes: [\"../x:/x\"]", "« ../x » sort du dossier"),
        ("volumes: [\"./a/../../x:/x\"]", "sort du dossier"),
        ("volumes: [\"./lien:/x\"]", "« ./lien » mène hors du projet"),
        ("volumes: [\"/var/run/docker.sock:/s\"]", "jamais permis"),
        (
            "volumes: [\"/run/user/1000/podman/podman.sock:/s\"]",
            "jamais permis",
        ),
        ("volumes: [\"./a:/x:rshared\"]", "le mode « rshared »"),
        ("volumes: [\"a:b:c:d\"]", "ne se lit pas"),
        (
            "volumes: [\"base:/x\"]",
            "le volume « base » n'est pas déclaré",
        ),
        (
            "volumes: [{ type: bind, source: /etc, target: /x }]",
            "« /etc » sort",
        ),
        (
            "volumes: [{ type: volume, source: /etc, target: /x }]",
            "de type",
        ),
        (
            "volumes: [{ type: npipe, source: a, target: /x }]",
            "de type",
        ),
        (
            "volumes: [{ type: bind, source: ./a, target: /x, bind: { propagation: shared } }]",
            "« volumes.bind »",
        ),
        (
            "volumes: [{ type: volume, source: a, target: /x, volume: { subpath: b } }]",
            "« volumes.volume »",
        ),
        ("networks: [autre]", "le réseau « autre » n'est pas déclaré"),
        ("networks: 3", "une liste ou une table"),
        ("environment: 3", "des variables forment une liste"),
        ("env_file: ../x", "« ../x » sort"),
        ("env_file: x", "« x » n'existe pas"),
        ("ports: [\"53:53/udp\"]", "un port TCP à la fois"),
        ("ports: [\"3000-3005:80\"]", "un port TCP à la fois"),
        ("ports: [\"0:80\"]", "un port TCP à la fois"),
        (
            "ports: [{ target: 53, protocol: udp }]",
            "un port TCP à la fois",
        ),
        (
            "command: \"${CLE}\"",
            "un secret du coffre ne se met que dans « environment »",
        ),
        (
            "command: \"${ABSENTE:?donne-la}\"",
            "la variable « ABSENTE » manque (fichier .env, ou coffre) donne-la",
        ),
        (
            "command: [x, \"${CLE}\"]",
            "un secret du coffre ne se met que dans « environment »",
        ),
        ("command: \"${A\"", "il manque une accolade"),
        ("command: \"$1\"", "variable mal écrite"),
        ("command: \"${A!b}\"", "variable mal écrite"),
        ("command: \"${A:}\"", "variable mal écrite"),
        (
            "build: { context: ., network: host }",
            "« build.network » n'est pas permis",
        ),
        (
            "build: { context: ., args: [CLE] }",
            "ne va pas dans une image",
        ),
        (
            "build: { context: ., ssh: [default] }",
            "« build.ssh » n'est pas permis",
        ),
        ("build: { context: https://x.y/z.git }", ""),
        ("build: { context: ., dockerfile: ../D }", "« ./../D » sort"),
    ] {
        match web(lignes) {
            Err(e) => {
                assert_eq!(e.len(), 1, "{lignes} : {e:?}");
                assert!(e[0].contains(attendu), "{lignes} : {e:?}");
                assert!(e[0].ends_with('.'), "{e:?}");
            }
            // Une adresse n'est qu'un dossier du projet au nom étrange.
            Ok(c) => assert_eq!(corps(&c)["build"]["context"], "https:/x.y/z.git"),
        }
    }
    for (fichier, attendu) in [
        (
            "include: [a]\nservices: { a: { image: b } }",
            "lit un autre fichier",
        ),
        (
            "secrets: { a: { file: /etc/passwd } }\nservices: { a: { image: b } }",
            "le coffre",
        ),
        (
            "volumes: { v: { external: true } }\nservices: { a: { image: b } }",
            "un volume d'ailleurs",
        ),
        (
            "volumes: { v: { driver_opts: { device: / } } }\nservices: { a: { image: b } }",
            "peut monter un dossier",
        ),
        (
            "volumes: { v: { driver: nfs } }\nservices: { a: { image: b } }",
            "« driver » n'est pas connu",
        ),
        (
            "networks: { n: { external: true } }\nservices: { a: { image: b } }",
            "un réseau d'ailleurs",
        ),
        (
            "networks: { n: { driver: host } }\nservices: { a: { image: b } }",
            "seul « bridge »",
        ),
        (
            "networks: { n: { driver_opts: {} } }\nservices: { a: { image: b } }",
            "« driver_opts » n'est pas connu",
        ),
        ("services: {}", "aucun service"),
        ("services: { A: { image: b } }", "en minuscules"),
        ("services: { \"\": { image: b } }", "en minuscules"),
        (
            "services: { binome-passerelle: { image: b } }",
            "en minuscules",
        ),
        ("services: { a: }", "le service est vide"),
        (
            "services: { a: { init: true } }",
            "il manque « image » ou « build »",
        ),
        (
            "services: { a: { image: --privileged } }",
            "n'est pas un nom d'image",
        ),
        ("- a", "des services sont attendus"),
        ("a: [", "illisible"),
    ] {
        let e = lire(fichier).unwrap_err();
        assert_eq!(e.len(), 1, "{fichier} : {e:?}");
        assert!(e[0].contains(attendu), "{fichier} : {e:?}");
    }
    let nomme = |n: usize| {
        lire(&format!(
            "services: {{ {}: {{ image: b }} }}",
            "a".repeat(n)
        ))
    };
    assert!(nomme(40).is_ok());
    assert!(nomme(41).unwrap_err()[0].contains("en minuscules"));
    // Toutes les raisons d'un coup.
    assert_eq!(web("privileged: true\npid: host").unwrap_err().len(), 2);
}

#[test]
fn the_engine_never_gets_a_path_that_an_agent_could_change() {
    let c = lire(
        "services: { a: { build: { context: web, dockerfile: ../D }, volumes: ['.:/app', './src:/src', 'v:/v'] }, b: { image: x, volumes: ['.:/app:ro'] }, c: { build: . } }\nvolumes: { v: }",
    )
    .unwrap();
    assert_eq!(c.partiels(), ["a"]);
    assert_eq!(c.contextes(), [("web", Some("D")), ("", None)]);
    let v = c.composition(&cadre());
    let a = &v["services"]["a"];
    assert_eq!(
        a["build"],
        json!({ "context": "/c/web", "dockerfile": "/c/D" })
    );
    assert_eq!(a["volumes"][0]["source"], "/p");
    assert_eq!(a["volumes"][0]["type"], "bind");
    assert_eq!(a["volumes"][1]["volume"]["subpath"], "src");
    assert_eq!(a["volumes"][2]["source"], "v");
    assert_eq!(v["services"]["b"]["volumes"][0]["source"], "/p");
    // Le projet entier se monte sans le volume.
    let c = web("volumes: ['.:/app']").unwrap();
    assert!(c.partiels().is_empty() && c.contextes().is_empty());
    assert!(c.composition(&cadre())["volumes"].get(PROJET).is_none());
}

#[test]
fn a_file_cannot_write_the_mark_of_a_secret() {
    for (texte, attendu) in [
        (
            r#"services: { a: { image: x, environment: { A: "\u0001HOME\u0002" } } }"#,
            "caractère de contrôle",
        ),
        (
            r#"services: { a: { image: x, environment: { A: "HOME\u0002" } } }"#,
            "caractère de contrôle",
        ),
        (
            r#"services: { a: { image: x, environment: { "\u0001A": b } } }"#,
            "caractère de contrôle",
        ),
        (r#""x-\u0001": 1"#, "caractère de contrôle"),
        (
            "services: { a: { image: x, env_file: marque.env } }",
            "« marque.env » contient un caractère de contrôle",
        ),
        (
            "services: { a: { image: x, volumes: ['./etrange:/e'] } }",
            "« ./etrange » a un nom",
        ),
        (
            "services: { a: { image: x } }\nvolumes: { binome-projet: }",
            "est pris par Binome",
        ),
    ] {
        let e = lire(texte).unwrap_err();
        assert_eq!(e.len(), 1, "{texte} : {e:?}");
        assert!(e[0].contains(attendu), "{texte} : {e:?}");
    }
    let variables = BTreeMap::from([("A".to_string(), "\u{1}HOME\u{2}".to_string())]);
    let monde = Monde {
        variables: &variables,
        secrets: &[],
        chemin: &chemin,
        texte: &texte,
    };
    let e = Compose::lire("c", "services: { a: { image: x } }", &monde).unwrap_err();
    assert!(e[0].contains("caractère de contrôle"), "{e:?}");
}

#[test]
fn an_exploding_file_is_refused() {
    let mut t = String::from("a0: &a0 [x, x, x, x, x, x, x, x, x]\n");
    for i in 1..12 {
        let p = format!("*a{}", i - 1);
        t.push_str(&format!("a{i}: &a{i} [{}]\n", [p.as_str(); 9].join(", ")));
    }
    assert!(lire(&t).unwrap_err()[0].contains("illisible"));
}

#[test]
fn harmless_settings_pass() {
    let c = web(
        "privileged: false\nnetwork_mode: bridge\nsecurity_opt: [\"no-new-privileges:true\"]\nx-a: 1\nuser: \"1000\"\nnetworks: { default: { aliases: [w], ipv4_address: 1.2.3.4 } }\nextra_hosts: [\"a:1.2.3.4\"]\nlogging: {}\nhealthcheck: { test: [CMD, x] }",
    )
    .unwrap();
    assert_eq!(
        corps(&c),
        json!({ "image": "nginx", "user": "1000", "extra_hosts": ["a:1.2.3.4"],
                "networks": { "default": { "aliases": ["w"] } }, "healthcheck": { "test": ["CMD", "x"] } })
    );
    assert_eq!(c.notes, ["web : « logging » est laissé de côté."]);
    let v = c.composition(&cadre());
    assert_eq!(v["services"][PASSERELLE]["networks"], json!(["default"]));
    assert_eq!(
        corps(&web("network_mode: none").unwrap())["network_mode"],
        "none"
    );
    let c = lire("version: '3'\nname: x\nvolumes: { v: { external: false, driver: local, name: z } }\nnetworks: { n: { external: false, driver: bridge, ipam: {} } }\nservices: { a: { image: b, networks: [n, default], volumes: [{ type: volume, source: v, target: /v, volume: { nocopy: true } }, { type: tmpfs, target: /t }, /seul] } }").unwrap();
    assert_eq!(c.notes.len(), 2, "{:?}", c.notes);
    assert!(c.partiels().is_empty(), "un volume n'est pas au projet");
    assert_eq!(
        corps(&c)["volumes"],
        json!([{ "type": "volume", "source": "v", "target": "/v" }, { "type": "tmpfs", "target": "/t" },
               { "type": "volume", "target": "/seul" }])
    );
}

#[test]
fn a_list_is_read_and_written_like_a_text() {
    let c = web(
        "command: [\"$PORT\", \"5$$\"]\nvolumes: [{ type: bind, source: ./a, target: /x, bind: { create_host_path: true } }]",
    )
    .unwrap();
    assert_eq!(c.services[0].corps["command"], json!(["8080", "5$"]));
    assert_eq!(corps(&c)["command"], json!(["8080", "5$$"]));
    assert_eq!(
        corps(&c)["volumes"],
        json!([{ "type": "bind", "source": "a", "target": "/x" }])
    );
}

#[test]
fn a_service_of_a_profile_stays_out() {
    let c = lire("services: { a: { image: b, profiles: [] }, outils: { image: c, privileged: true, profiles: [dev] } }").unwrap();
    assert_eq!(c.services.len(), 1);
    assert!(c.notes[0].starts_with("outils : son profil"));
}

#[test]
fn at_most_thirty_services() {
    let n = |n: usize| {
        let s: String = (0..n)
            .map(|i| format!("  s{i}: {{ image: a }}\n"))
            .collect();
        lire(&format!("services:\n{s}"))
    };
    assert!(n(30).is_ok());
    assert!(n(31).unwrap_err()[0].contains("30 services au plus"));
}

#[test]
fn variables_are_read_like_compose_does() {
    let v = |t: &str| {
        let c = web(&format!("command: \"{t}\"")).unwrap();
        c.services[0].corps["command"].as_str().unwrap().to_string()
    };
    for (t, attendu) in [
        ("a$PORT-b", "a8080-b"),
        ("${PORT}", "8080"),
        ("${ABSENTE}", ""),
        ("${ABSENTE:-x}", "x"),
        ("${ABSENTE-x}", "x"),
        ("${VIDE:-x}", "x"),
        ("${VIDE-x}", ""),
        ("${PORT:-x}", "8080"),
        ("${ABSENTE:-${PORT}y}z", "8080yz"),
        ("${PORT:+oui}", "oui"),
        ("${VIDE:+oui}", ""),
        ("${VIDE+oui}", "oui"),
        ("${PORT:?r}", "8080"),
        ("$$PORT", "$PORT"),
        ("rien", "rien"),
    ] {
        assert_eq!(v(t), attendu, "{t}");
    }
}

#[test]
fn paths_start_from_the_file() {
    let c = dans(
        "web/compose.yaml",
        "services: { a: { build: { context: .., dockerfile: web/D, args: { A: 1, HOME: null }, tags: [x] }, env_file: [a.env, { path: z, required: false }], environment: { B: autre } } }",
    )
    .unwrap();
    assert_eq!(
        corps(&c),
        json!({ "build": { "context": "", "dockerfile": "web/D", "args": { "A": "1" } },
                "environment": { "A": "1", "B": "autre" } })
    );
    assert_eq!(c.notes, ["a : « tags » est laissé de côté."]);
}

#[test]
fn the_page_to_show_is_found() {
    let c = lire("services:\n  db: { image: a, ports: ['5432:5432'] }\n  site: { image: b, ports: [{ target: 3000, published: 80 }, '127.0.0.1:81:9000/tcp', 7] }\n  muet: { image: c }").unwrap();
    assert_eq!(c.page(), Some(("site", 3000)));
    assert_eq!(
        c.publies().iter().map(|p| p.0).collect::<Vec<_>>(),
        [5432, 80, 81]
    );
    let m = |s, p| c.montrer(s, p);
    assert_eq!(m(None, None), Ok(Some(("site", 3000))));
    assert_eq!(m(None, Some(9000)), Ok(Some(("site", 9000))));
    assert_eq!(
        m(None, Some(1)),
        Ok(Some(("db", 1))),
        "à défaut, le premier"
    );
    assert_eq!(m(Some("db"), None), Ok(Some(("db", 5432))));
    assert_eq!(m(Some("muet"), Some(8)), Ok(Some(("muet", 8))));
    assert!(
        m(Some("muet"), None)
            .unwrap_err()
            .contains("ne publie aucun port")
    );
    assert_eq!(
        m(Some("x"), None).unwrap_err(),
        "Le fichier Compose n'a pas de service « x ». Services : db, site, muet."
    );
    let base = web("ports: ['6379:6379']").unwrap();
    assert_eq!(base.page(), None);
}

#[test]
fn an_env_file_is_read_line_by_line() {
    let e = lire_env(
        "# non\nexport A = 1 # commentaire\nB=\"x # y\" z\nC='d'\nD=a#b\nE\n=f\nG-H=1\nVIDE=",
    );
    let attendu = [
        ("A", "1"),
        ("B", "x # y"),
        ("C", "d"),
        ("D", "a#b"),
        ("VIDE", ""),
    ];
    assert_eq!(
        e.iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect::<Vec<_>>(),
        attendu
    );
}
