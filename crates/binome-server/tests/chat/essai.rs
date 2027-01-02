//! L'outil `essayer_carte` (`docs/cartes.md`, § 5) : ce qu'il demande au
//! navigateur, ce qu'il rend, et au nom de qui agit la page. Le Chromium est
//! faux (`faux-essai.js`) ; un vrai l'essaie dans `web/e2e/echanges.spec.ts`.

use super::*;

impl Env {
    fn poser_essai(&self, scenario: Value) {
        let p = self.bin.path().join("chromium");
        std::fs::write(&p, include_str!("faux-essai.js")).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        let s = self.bin.path().join("chromium.scenario");
        std::fs::write(s, scenario.to_string()).unwrap();
        let _ = std::fs::remove_file(self.bin.path().join("chromium.journal"));
    }

    /// Ce que le faux navigateur a noté.
    fn note(&self) -> Vec<Value> {
        let j = std::fs::read_to_string(self.bin.path().join("chromium.journal"));
        let j = j.unwrap_or_default();
        let lignes = j.lines().map(|l| serde_json::from_str(l).unwrap());
        lignes.collect()
    }

    fn recus(&self, methode: &str) -> Vec<Value> {
        let l = self.note().into_iter().filter(|v| v["m"] == methode);
        l.map(|v| v["p"].clone()).collect()
    }

    async fn a_essayer(&self, titre: &str) -> String {
        let t = self
            .ok(
                "a1",
                "creer_carte",
                json!({ "titre": titre, "html": "<p>a</p>", "manifeste": { "publie": ["projet/n"] } }),
            )
            .await;
        second_word(&t)
    }

    /// Le navigateur du dernier essai est fermé et son profil jeté.
    async fn essai_ferme(&self) {
        let d = self.note()[0].clone();
        let profil = d["options"].as_array().unwrap().iter();
        let profil = profil
            .filter_map(|o| o.as_str().unwrap().strip_prefix("--user-data-dir="))
            .next()
            .unwrap()
            .to_string();
        assert!(profil.contains("binome-essai-"), "{profil}");
        assert!(!Path::new(&profil).exists());
        assert!(!Path::new(&format!("/proc/{}", d["demarre"])).exists());
    }
}

/// Sans navigateur sur la machine : celui de Binome, qui joint l'interface et
/// l'origine des cartes par ses relais.
#[tokio::test]
async fn a_card_is_tried_in_the_browser_of_binome() {
    let e = env_container(two_agents(), ContainerPref::Off, &["podman"]).await;
    let origine = e.origine_des_cartes().await;
    std::fs::create_dir(e.bin.path().join("image-navigateur")).unwrap();
    e.poser_programme("image-navigateur/chromium", include_bytes!("faux-essai.js"));
    let a = e.a_essayer("Une").await;
    let r = e
        .ok("a1", "essayer_carte", json!({ "id": a, "attendre": 0 }))
        .await;
    assert!(r.contains("ouverte pour de vrai"), "{r}");
    let runs = e.engine_calls_starting("podman run ");
    let run = runs.last().unwrap();
    let moteur = e.host.rsplit(':').next().unwrap();
    let origine = origine.rsplit(':').next().unwrap();
    for voulu in [
        format!(
            "=3128=/run/binome/proxy.sock,{moteur}=/run/binome/p{moteur}.sock,{origine}=/run/binome/p{origine}.sock "
        ),
        " --proxy-server=http://127.0.0.1:3128 ".into(),
    ] {
        assert!(run.contains(&voulu), "{voulu} : {run}");
    }
    assert!(!run.contains("proxy-bypass-list"), "{run}");
}

/// Un projet dont l'origine des cartes est ouverte.
async fn pret() -> Env {
    let e = env(two_agents()).await;
    e.origine_des_cartes().await;
    e
}

/// Le navigateur de la machine part d'un profil neuf, qui s'en va avec lui.
#[tokio::test]
async fn the_profile_of_a_trial_leaves_with_it() {
    let e = pret().await;
    e.poser_essai(json!({}));
    let a = e.a_essayer("Une").await;
    e.ok("a1", "essayer_carte", json!({ "id": a, "attendre": 0 }))
        .await;
    let note = e.note().into_iter().find(|v| !v["demarre"].is_null());
    let note = note.unwrap();
    let profil = Path::new(note["profil"].as_str().expect("il existe au départ"));
    for _ in 0..100 {
        if !profil.exists() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("le profil reste : {profil:?}");
}

/// La souris du journal, en mots courts.
fn souris(e: &Env) -> Vec<String> {
    e.recus("Input.dispatchMouseEvent")
        .iter()
        .map(|p| {
            format!(
                "{} {},{}{}{}{}",
                p["type"].as_str().unwrap().trim_start_matches("mouse"),
                p["x"],
                p["y"],
                p["clickCount"]
                    .as_u64()
                    .map_or(String::new(), |n| format!(" ×{n}")),
                p["buttons"]
                    .as_u64()
                    .map_or(String::new(), |_| " tenu".into()),
                p["deltaY"]
                    .as_f64()
                    .map_or(String::new(), |d| format!(" molette {},{d}", p["deltaX"])),
            )
        })
        .collect()
}

#[tokio::test]
async fn an_agent_tries_a_card_and_reads_what_happened() {
    let e = pret().await;
    e.poser_essai(json!({}));
    let (a, b) = (e.a_essayer("Une").await, e.a_essayer("Deux").await);
    let url = |r: &str| format!("http://{}/api/projects/{}/cartes/{a}{r}", e.host, e.project);
    let poster = async |r: &str, corps: Value| {
        let q = http().post(url(r)).header("x-binome-token", TOKEN);
        q.json(&corps).send().await.unwrap().status().as_u16()
    };
    assert_eq!(
        poster(
            "/emettre",
            json!({ "sujet": "projet/n", "donnees": "avant" })
        )
        .await,
        200
    );
    let essai = e.rpc(
        "a1",
        json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "essayer_carte", "arguments": {
            "id": a, "avec": [b, a], "theme": "papier", "attendre": 0.1,
            "gestes": [{ "action": "attendre", "secondes": 2 }, { "action": "cliquer", "cible": "Ajouter" }],
        } } }),
    );
    let pendant = async {
        // Le billet de la page, comme le navigateur le reçoit.
        let adresse = loop {
            if let Some(p) = e.recus("Page.navigate").first() {
                break p["url"].as_str().unwrap().to_string();
            }
            tokio::time::sleep(Duration::from_millis(30)).await;
        };
        let billet = adresse.split("essai=").nth(1).unwrap();
        let billet = billet.split('&').next().unwrap().to_string();
        assert_eq!(
            adresse,
            format!(
                "http://127.0.0.1:{}/?essai={billet}&projet={}&cartes={a},{b}&theme=papier#token={TOKEN}",
                e.host.rsplit(':').next().unwrap(),
                e.project
            )
        );
        // Elle agit au nom de l'agent, quoi qu'elle dise, et sans être là.
        let ws = format!(
            "ws://{}/ws/projects/{}?token={TOKEN}&essai=",
            e.host, e.project
        );
        assert!(connect_async(format!("{ws}inconnu")).await.is_err());
        let mut temoin = Client::join(&e.host, &e.project, "Zoé").await;
        let (mut page, _) = connect_async(format!("{ws}{billet}")).await.unwrap();
        let moi =
            json!({ "type": "hello", "actor": { "id": "x", "name": "Intrus", "kind": "human" } });
        page.send(Message::Text(moi.to_string().into()))
            .await
            .unwrap();
        let mut trames = Vec::new();
        while let Message::Text(t) = next(&mut page).await {
            trames.push(t.to_string());
        }
        assert!(!trames.concat().contains("Intrus"), "{trames:?}");
        page.send(Message::Text(
            json!({ "type": "say", "channel": "fil", "text": "je suis qui ?" })
                .to_string()
                .into(),
        ))
        .await
        .unwrap();
        temoin
            .expect("la page parle", |v| v.to_string().contains("je suis qui ?"))
            .await;
        // Une erreur pendant l'essai est rendue à l'agent, pas au fil.
        assert_eq!(poster("/erreurs", json!({ "message": "boum" })).await, 204);
        assert_eq!(
            poster(
                "/emettre",
                json!({ "sujet": "projet/n", "donnees": "pendant" })
            )
            .await,
            200
        );
        ws + &billet
    };
    let limite = Duration::from_secs(20);
    let (r, ws) = tokio::time::timeout(limite, async { tokio::join!(essai, pendant) })
        .await
        .expect("l'essai finit");
    let contenu = &r["result"]["content"];
    assert_eq!(r["result"]["isError"], false, "{r}");
    assert_eq!(
        contenu[1],
        json!({ "type": "image", "data": "cG5n", "mimeType": "image/png" })
    );
    let texte = contenu[0]["text"].as_str().unwrap();
    let parties: Vec<&str> = texte.split("\n\n").collect();
    assert_eq!(
        parties[0],
        format!(
            "Essai de la carte « Une » ({a}) avec 1 autre, ouverte pour de vrai dans le projet."
        )
    );
    assert_eq!(
        parties[1],
        "Gestes :\n1. attendre : fait\n2. cliquer : fait"
    );
    assert_eq!(
        parties[2],
        "Erreurs depuis la dernière modification :\n- « Une » : boum"
    );
    assert_eq!(
        parties[3],
        format!("Console :\nbonjour de cadre-{a} 3 Array(2) \nbonjour de cadre-{b} 3 Array(2) ")
    );
    assert!(
        parties[4].starts_with("Événements échangés pendant l'essai :\n"),
        "{texte}"
    );
    assert!(parties[4].contains("pendant\""), "{texte}");
    assert!(!parties[4].contains("avant"), "{texte}");
    assert_eq!(
        parties[5],
        format!("Texte affiché :\nTexte de cadre-{a}\nfin")
    );
    assert_eq!(parties.len(), 6);

    // Deux cartes l'une sous l'autre, avec leurs marges.
    assert_eq!(
        e.recus("Emulation.setDeviceMetricsOverride"),
        [json!({ "width": 392, "height": 528, "deviceScaleFactor": 1, "mobile": false })]
    );
    assert!(e.recus("Emulation.setTouchEmulationEnabled").is_empty());
    assert_eq!(
        e.recus("Target.attachToTarget"),
        [json!({ "targetId": "p", "flatten": true })]
    );
    e.essai_ferme().await;

    // Le billet ne sert plus ; la page a parlé au nom de l'agent.
    assert!(connect_async(ws).await.is_err());
    let h = e.history().await;
    let dit = messages(&h);
    let dit = dit.iter().find(|m| m["text"] == "je suis qui ?").unwrap();
    assert_eq!(dit["authorKind"], "agent");
    let fil = h.to_string();
    assert!(!fil.contains("a une erreur"), "{fil}");
    // Après l'essai, une nouvelle erreur se dit de nouveau au créateur.
    e.ok(
        "a1",
        "modifier_carte",
        json!({ "id": a, "remplacements": [{ "champ": "html", "avant": "<p>a</p>", "apres": "<p>b</p>" }] }),
    )
    .await;
    assert_eq!(poster("/erreurs", json!({ "message": "bam" })).await, 204);
    e.wait_history("l'agent est prévenu", |h| {
        h.to_string().contains("a une erreur")
    })
    .await;
}

#[tokio::test]
async fn gestures_become_real_input_in_the_right_card() {
    let e = pret().await;
    e.poser_essai(json!({}));
    let (a, b) = (e.a_essayer("Une").await, e.a_essayer("Deux").await);
    let r = e
        .ok(
            "a1",
            "essayer_carte",
            json!({ "id": a, "avec": [b], "taille": "telephone", "attendre": 0, "gestes": [
                { "action": "cliquer", "cible": "Ajouter" },
                { "action": "double_cliquer", "x": 5, "y": 6, "carte": b },
                { "action": "survoler", "x": 1, "y": 2 },
                { "action": "defiler", "dy": 40, "dx": 3 },
                { "action": "glisser", "x": 0, "y": 0, "dx": 80, "dy": -8 },
                { "action": "ecrire", "cible": "Nom", "texte": "Zoé" },
                { "action": "ecrire", "cible": "Nom", "texte": "" },
                { "action": "ecrire", "cible": "Sorte", "texte": "liste" },
                { "action": "touche", "texte": "Enter" },
                { "action": "touche", "cible": "Nom", "texte": "a" },
            ] }),
        )
        .await;
    assert!(r.contains("10. touche : fait"), "{r}");
    assert!(
        r.contains("Erreurs depuis la dernière modification : aucune."),
        "{r}"
    );
    let clic = |x: u32, y: u32| {
        vec![
            format!("Moved {x},{y}"),
            format!("Pressed {x},{y} ×1"),
            format!("Released {x},{y} ×1"),
        ]
    };
    // Le cadre est en 16,60 ; celui de la seconde carte 300 plus bas.
    let mut voulu = clic(26, 80);
    voulu.extend(clic(21, 366));
    voulu.extend(["Pressed 21,366 ×2", "Released 21,366 ×2"].map(String::from));
    voulu.push("Moved 17,62".into());
    voulu.push("Wheel 166,160 molette 3,40".into());
    voulu.push("Moved 16,60".into());
    voulu.push("Pressed 16,60 ×1 tenu".into());
    for i in 1..=8 {
        voulu.push(format!("Moved {},{} ×1 tenu", 16 + 10 * i, 60 - i));
    }
    voulu.push("Released 96,52 ×1 tenu".into());
    // Écrire donne d'abord le clavier au champ, sauf dans une liste.
    voulu.extend(clic(26, 80));
    voulu.extend(clic(26, 80));
    voulu.extend(clic(26, 80));
    assert_eq!(souris(&e), voulu);
    assert_eq!(e.recus("Input.insertText"), [json!({ "text": "Zoé" })]);
    let touches: Vec<String> = e
        .recus("Input.dispatchKeyEvent")
        .iter()
        .step_by(2)
        .map(|p| p["key"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(touches, ["a", "a", "Delete", "Enter", "a"]);
    let remplis: Vec<Value> = e
        .recus("Runtime.callFunctionOn")
        .iter()
        .filter(|p| p["arguments"] != json!([]))
        .map(|p| json!([p["objectId"], p["arguments"][0]["value"]]))
        .collect();
    assert_eq!(
        json!(remplis),
        json!([
            [format!("cadre-{a}:Nom"), "Zoé"],
            [format!("cadre-{a}:Nom"), ""],
            [format!("cadre-{a}:Sorte"), "liste"]
        ])
    );
    // Un téléphone : plein écran, une carte sous l'autre, au doigt.
    assert_eq!(
        e.recus("Emulation.setDeviceMetricsOverride"),
        [json!({ "width": 390, "height": 1688, "deviceScaleFactor": 1, "mobile": true })]
    );
    assert_eq!(e.recus("Emulation.setTouchEmulationEnabled").len(), 1);
    let adresse = e.recus("Page.navigate")[0]["url"].to_string();
    assert!(adresse.contains("&pleine=1#token="), "{adresse}");
    assert!(!adresse.contains("theme"), "{adresse}");
}

#[tokio::test]
async fn a_failed_gesture_says_why_and_stops_the_rest() {
    let e = pret().await;
    e.poser_essai(json!({}));
    let a = e.a_essayer("Une").await;
    let gestes = |v: Value| json!({ "id": a, "attendre": 0, "gestes": v });
    let essai = async |v: Value| {
        let r = e.ok("a1", "essayer_carte", gestes(v)).await;
        r.split("\n\n").nth(1).unwrap().to_string()
    };
    let (absent, vide, refuse, bizarre) = (
        json!([{ "action": "cliquer", "cible": "absent" }, { "action": "attendre" }]),
        json!([{ "action": "survoler", "cible": "vide" }]),
        json!([{ "action": "ecrire", "cible": "Sorte", "texte": "refusé" }]),
        json!([{ "action": "ecrire", "cible": "Sorte", "texte": "bizarre" }]),
    );
    assert_eq!(
        essai(absent).await,
        "Gestes :\n1. cliquer : raté, rien ne répond à « absent ». Dans la carte : button « Ajouter ».\nLes gestes suivants n'ont pas été faits."
    );
    assert_eq!(
        essai(vide).await,
        "Gestes :\n1. survoler : raté, rien ne répond à « vide », et la carte n'a rien à actionner."
    );
    assert_eq!(
        essai(refuse).await,
        "Gestes :\n1. ecrire : raté, Pas d'option « refusé ». Options : a, b."
    );
    assert_eq!(
        essai(bizarre).await,
        "Gestes :\n1. ecrire : raté, ce champ ne s'écrit pas."
    );
    e.poser_essai(json!({ "sansCadre": true }));
    assert_eq!(
        essai(json!([{ "action": "survoler", "x": 1, "y": 1 }])).await,
        "Gestes :\n1. survoler : raté, la carte n'a pas de cadre."
    );
}

#[tokio::test]
async fn a_wrong_request_is_refused_before_any_browser_starts() {
    let e = pret().await;
    let a = e.a_essayer("Une").await;
    let sans = e.fails("a1", "essayer_carte", json!({ "id": a })).await;
    assert!(sans.contains("Chromium"), "{sans}");
    let ferme = env(two_agents()).await;
    ferme.poser_essai(json!({}));
    let b = ferme.a_essayer("Une").await;
    assert_eq!(
        ferme.fails("a1", "essayer_carte", json!({ "id": b })).await,
        "L'origine des cartes n'est pas démarrée."
    );
    e.poser_essai(json!({}));
    let vide = second_word(
        &e.ok("a1", "creer_carte", json!({ "titre": "Vide", "html": " " }))
            .await,
    );
    let g = |v: Value| json!({ "id": a, "gestes": [v] });
    // Quatre cartes passent : c'est le geste qui est refusé.
    let mut avec = Vec::new();
    for titre in ["Deux", "Trois", "Quatre"] {
        avec.push(e.a_essayer(titre).await);
    }
    for (args, dit) in [
        (json!({ "id": "absente" }), "absente".to_string()),
        (
            json!({ "id": vide }),
            format!("La carte « Vide » ({vide}) n'a pas de code : rien à essayer."),
        ),
        (
            json!({ "id": a, "avec": "b" }),
            "Argument « avec » invalide".into(),
        ),
        (
            json!({ "id": a, "avec": ["1", "2", "3", "4"] }),
            "Au plus 4 cartes à la fois.".into(),
        ),
        (
            json!({ "id": a, "avec": avec, "gestes": [{ "action": "danser" }] }),
            "Geste 1 (danser) : action inconnue".into(),
        ),
        (
            json!({ "id": a, "gestes": "clic" }),
            "Argument « gestes » invalide".into(),
        ),
        (
            json!({ "id": a, "gestes": vec![json!({ "action": "attendre" }); 31] }),
            "Au plus 30 gestes par essai.".into(),
        ),
        // Trente passent : c'est le thème qui est refusé.
        (
            json!({ "id": a, "theme": "rose", "gestes": vec![json!({ "action": "attendre" }); 30] }),
            "« theme » vaut encre ou papier.".into(),
        ),
        (
            json!({ "id": a, "taille": "montre" }),
            "« taille » vaut carte ou telephone.".into(),
        ),
        (
            json!({ "id": a, "theme": "rose" }),
            "« theme » vaut encre ou papier.".into(),
        ),
        (
            json!({ "id": a, "attendre": 21 }),
            "Argument « attendre » invalide : on attend de 0 à 20 secondes.".into(),
        ),
        (
            g(json!({ "action": "danser" })),
            "Geste 1 (danser) : action inconnue « danser » (possibles : cliquer, ".into(),
        ),
        (
            g(json!({ "action": "cliquer" })),
            "Geste 1 (cliquer) : il faut une cible, ou x et y.".into(),
        ),
        (
            g(json!({ "action": "survoler", "x": 1 })),
            "il faut une cible, ou x et y.".into(),
        ),
        (
            g(json!({ "action": "glisser", "x": 1, "y": 1 })),
            "il faut dx ou dy.".into(),
        ),
        (
            g(json!({ "action": "defiler", "dx": 4 })),
            "il faut dy.".into(),
        ),
        (
            g(json!({ "action": "ecrire", "texte": "a" })),
            "il faut la cible, un champ.".into(),
        ),
        (
            g(json!({ "action": "ecrire", "cible": "a" })),
            "il faut texte.".into(),
        ),
        (g(json!({ "action": "touche" })), "il faut texte.".into()),
        (
            g(json!({ "action": "touche", "texte": "Entrée" })),
            "Touche inconnue".into(),
        ),
        (
            g(json!({ "action": "attendre", "secondes": -1 })),
            "on attend de 0 à 20 secondes.".into(),
        ),
        (
            g(json!({ "action": "survoler", "cible": "a", "carte": "autre" })),
            "la carte « autre » n'est pas ouverte : ajoute-la à « avec ».".into(),
        ),
    ] {
        let r = e.fails("a1", "essayer_carte", args.clone()).await;
        assert!(r.contains(&dit), "{args} : {r}");
    }
    assert!(e.note().is_empty());
}

#[tokio::test]
async fn a_page_that_does_not_open_is_told_and_the_browser_closed() {
    let e = pret().await;
    let a = e.a_essayer("Une").await;
    for (scenario, dit) in [
        (
            json!({ "sansPage": true }),
            "Le navigateur n'a pas de page.".to_string(),
        ),
        (
            json!({ "refus": "net::ERR" }),
            "L'interface de Binome ne s'ouvre pas : net::ERR.".into(),
        ),
        (
            json!({ "dit": "Carte figée" }),
            format!("La carte {a} ne s'ouvre pas : Carte figée"),
        ),
    ] {
        e.poser_essai(scenario);
        assert_eq!(
            e.fails("a1", "essayer_carte", json!({ "id": a })).await,
            dit
        );
        e.essai_ferme().await;
    }
    // Un programme qui n'en est pas un.
    std::fs::write(e.bin.path().join("chromium"), "#!/bin/sh\nexit 3\n").unwrap();
    e.fails("a1", "essayer_carte", json!({ "id": a })).await;
    // Rien ne s'ouvre pendant un arrêt d'urgence.
    e.poser_essai(json!({}));
    super::securite::emergency(&e, json!({ "scope": "project", "projectId": e.project })).await;
    let r = e.fails("a1", "essayer_carte", json!({ "id": a })).await;
    assert!(r.contains("arrêt"), "{r}");
    assert!(e.note().is_empty());
}

#[tokio::test]
async fn a_talkative_card_does_not_fill_the_answer() {
    let e = pret().await;
    let a = e.a_essayer("Une").await;
    e.poser_essai(json!({ "bavard": 40 }));
    let dit = e.ok("a1", "essayer_carte", json!({ "id": a })).await;
    // Trente lignes de console, avec celle du début.
    assert!(dit.contains("\nligne 29.\n"), "{dit}");
    assert!(!dit.contains("ligne 30."), "{dit}");
    e.essai_ferme().await;
}

#[tokio::test]
async fn a_card_that_never_loads_is_given_up() {
    let e = pret().await;
    let a = e.a_essayer("Une").await;
    e.poser_essai(json!({ "jamais": true }));
    let depart = tokio::time::Instant::now();
    let patient = reqwest::Client::builder()
        .timeout(Duration::from_secs(60))
        .build()
        .unwrap();
    let appel = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {
        "name": "essayer_carte", "arguments": { "id": a } } });
    let r = patient
        .post(e.mcp_url("a1"))
        .header("x-binome-token", TOKEN);
    let r: Value = r.json(&appel).send().await.unwrap().json().await.unwrap();
    assert_eq!(
        r["result"]["content"][0]["text"],
        "La carte ne s'est pas chargée : son code bloque-t-il la page ?"
    );
    assert!(depart.elapsed() >= Duration::from_secs(20));
    e.essai_ferme().await;
}
