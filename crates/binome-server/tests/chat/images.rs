//! Images jointes aux messages et `binome capture` (chantier 22a,
//! `docs/captures.md`) : envoi, vérification, service avec le jeton, blocs
//! reçus par un harness qui lit les images et par un autre qui ne les lit pas.

use super::*;

/// Le plus petit PNG crédible : seule sa signature compte pour le moteur.
const PNG: &[u8] = b"\x89PNG\r\n\x1a\nune image";
const PNG_BASE64: &str = "iVBORw0KGgp1bmUgaW1hZ2U=";

/// L'agent « Œil » passe par un second faux harness (`qwen-code`), qui annonce
/// `promptCapabilities.image` ; « Assistant » (`opencode`) ne l'annonce pas.
async fn env_images() -> Env {
    let e = env(vec![agent("a1", "Assistant")]).await;
    let script = format!(
        "#!/bin/sh\nd=$(dirname \"$0\")\nexport BINOME_FAUX_LOG=\"$d/prompts-$$.log\"\nexec {} --images \"$@\"\n",
        faux_harness().display()
    );
    let chemin = e.bin.path().join("qwen");
    std::fs::write(&chemin, script).unwrap();
    std::fs::set_permissions(&chemin, std::fs::Permissions::from_mode(0o755)).unwrap();
    e.state.agents().scan_and_connect().await;
    e.set_agents(vec![
        agent("a1", "Assistant"),
        json!({ "id": "a2", "name": "Œil", "harness": "qwen-code" }),
    ])
    .await;
    e
}

impl Env {
    async fn requete(
        &self,
        methode: reqwest::Method,
        chemin: &str,
        corps: &[u8],
    ) -> (u16, reqwest::header::HeaderMap, Vec<u8>) {
        let r = http()
            .request(methode, format!("http://{}{chemin}", self.host))
            .header("x-binome-token", TOKEN)
            .body(corps.to_vec())
            .send()
            .await
            .unwrap();
        (
            r.status().as_u16(),
            r.headers().clone(),
            r.bytes().await.unwrap().to_vec(),
        )
    }

    async fn poster(&self, chemin: &str, corps: &[u8]) -> (u16, String) {
        let (statut, _, corps) = self.requete(reqwest::Method::POST, chemin, corps).await;
        (statut, String::from_utf8(corps).unwrap())
    }

    fn images(&self) -> String {
        format!("/api/projects/{}/images", self.project)
    }

    /// Envoie une image au projet : sa référence.
    async fn image(&self, nom: &str) -> Value {
        let (statut, corps) = self
            .poster(&format!("{}?nom={nom}", self.images()), PNG)
            .await;
        assert_eq!(statut, 201, "{corps}");
        serde_json::from_str(&corps).unwrap()
    }

    async fn regler_projet(&self, reglages: Value) {
        let mut corps =
            json!({ "agents": self.state.store().project(&self.project).unwrap().agents });
        for (cle, valeur) in reglages.as_object().unwrap() {
            corps[cle] = valeur.clone();
        }
        let r = http()
            .put(format!(
                "http://{}/api/projects/{}/settings",
                self.host, self.project
            ))
            .header("x-binome-token", TOKEN)
            .json(&corps)
            .send()
            .await
            .unwrap();
        assert!(r.status().is_success(), "{}", r.text().await.unwrap());
    }
}

fn dire(texte: &str, images: &[&Value]) -> Value {
    json!({ "type": "say", "channel": "fil", "text": texte, "images": images })
}

#[tokio::test]
async fn an_agent_that_reads_images_receives_them_and_the_history_keeps_references() {
    let e = env_images().await;
    let mut c = e.join("Maître").await;
    let image = e.image("capture.png").await;
    assert_eq!(image["name"], "capture.png");
    assert_eq!(image["mime"], "image/png");
    assert_eq!(image["size"], PNG.len());

    c.send(dire("@Œil regarde", &[&image])).await;
    let trames = c.until("la réponse d'Œil", is_message("Œil", "done")).await;
    assert!(
        trames
            .iter()
            .any(|t| t["type"] == "agentImages" && t["agentId"] == "a2" && t["images"] == true)
    );
    let reponse = trames.last().unwrap()["message"]["text"].as_str().unwrap();
    assert!(
        reponse.ends_with(&format!("Images : image/png ({})", PNG_BASE64.len())),
        "{reponse}"
    );
    // Le bloc image suit le texte de son message, qui la nomme.
    let blocs = &e.prompts_of("Œil")[0];
    assert_eq!(blocs.len(), 3);
    assert_eq!(
        blocs[1],
        "[fil] Maître : @Œil regarde\n\nImages jointes : capture.png"
    );
    assert_eq!(blocs[2], format!("image:image/png:{PNG_BASE64}"));

    // L'historique garde la référence, jamais les octets.
    let h = e.quiet().await;
    assert_eq!(messages(&h)[0]["images"], json!([image]));
    assert_eq!(messages(&h)[0]["text"], "@Œil regarde");
    assert!(!h.to_string().contains(PNG_BASE64));
    assert_eq!(h["agents"][1]["images"], true);
    assert!(h["agents"][0].get("images").is_none(), "pas de session");
    // Aucun message système : rien n'a été perdu.
    assert_eq!(texts(&h, "Binome"), Vec::<String>::new());

    // La capacité est oubliée avec la session.
    c.send(json!({ "type": "say", "channel": "fil", "text": "@Œil /vider" }))
        .await;
    c.expect("la capacité oubliée", |v| {
        v["type"] == "agentImages" && v["images"].is_null()
    })
    .await;
}

#[tokio::test]
async fn an_agent_that_does_not_read_images_gets_the_text_and_the_thread_says_so() {
    let e = env_images().await;
    // « Autre » n'est pas proposé : son harness ne les lit pas non plus.
    e.set_agents(vec![
        agent("a1", "Assistant"),
        json!({ "id": "a2", "name": "Œil", "harness": "qwen-code" }),
        agent("a3", "Autre"),
    ])
    .await;
    let mut c = e.join("Maître").await;
    let (a, b) = (e.image("a.png").await, e.image("b.png").await);
    // Une image peut partir sans texte.
    c.send(dire("", &[&a, &b])).await;
    let systeme = c
        .expect("le message système", is_message("Binome", "done"))
        .await;
    assert_eq!(
        systeme["message"]["text"],
        "Images non transmises à « Assistant » : a.png, b.png. Cet agent ne lit pas les images, il a reçu le texte seul. Dans ce projet, les lisent : Œil."
    );
    let reponse = c
        .expect("la réponse", is_message("Assistant", "done"))
        .await;
    assert!(
        !reponse["message"]["text"]
            .as_str()
            .unwrap()
            .contains("Images :")
    );
    let blocs = &e.prompts_of("Assistant")[0];
    assert_eq!(blocs.len(), 2, "aucun bloc image");
    assert_eq!(
        blocs[1],
        "[fil] Maître : \n\nImages jointes que tu ne peux pas voir (ton harness n'accepte pas les images) : a.png, b.png"
    );
    let h = e.quiet().await;
    assert_eq!(h["agents"][0]["images"], false);
    assert_eq!(messages(&h)[0]["images"], json!([a, b]));
}

#[tokio::test]
async fn an_image_erased_from_the_disk_is_reported_too() {
    let e = env_images().await;
    let mut c = e.join("Maître").await;
    let image = e.image("a.png").await;
    let id = image["id"].as_str().unwrap();
    // L'agent travaille : le message attend, et l'image disparaît entre-temps.
    c.say("@Œil lent").await;
    c.expect("Œil travaille", is_state("a2", "thinking")).await;
    c.send(dire("@Œil et ça ?", &[&image])).await;
    c.expect("le message publié", |v| {
        v["message"]["images"][0]["id"] == id
    })
    .await;
    std::fs::remove_file(e.data.path().join(&e.project).join("images").join(id)).unwrap();
    c.send(json!({ "type": "stop", "agentId": "a2" })).await;
    // L'arrêt vide aussi la file : on renvoie, l'image n'existe plus.
    c.expect("Œil arrêté", is_message("Œil", "cancelled")).await;
    c.send(dire("@Œil et ça ?", &[&image])).await;
    let m = c.expect("le refus", is_message("Binome", "done")).await;
    assert_eq!(
        m["message"]["text"],
        "Message non envoyé : l'image « a.png » est introuvable. Joins-la de nouveau."
    );
}

#[tokio::test]
async fn a_command_never_swallows_an_image() {
    let e = env_images().await;
    let mut c = e.join("Maître").await;
    let image = e.image("a.png").await;
    c.send(dire("@Œil /contexte", &[&image])).await;
    c.expect("l'avis", |v| {
        v["message"]["text"]
            == "Une commande ne transmet pas d'image : écris un message pour montrer a.png."
    })
    .await;
}

#[tokio::test]
async fn too_many_images_or_a_made_up_one_refuse_the_whole_message() {
    let e = env_images().await;
    e.regler_projet(json!({ "imageMaxCount": 1 })).await;
    let mut c = e.join("Maître").await;
    let (a, b) = (e.image("a.png").await, e.image("b.png").await);
    c.send(dire("trop", &[&a, &b])).await;
    let m = c.expect("le refus", is_message("Binome", "done")).await;
    assert_eq!(
        m["message"]["text"],
        "Message non envoyé : 1 image au plus par message (réglage « Images par message »)."
    );
    e.regler_projet(json!({ "imageMaxCount": 2 })).await;
    c.send(dire("trop", &[&a, &b, &a])).await;
    let m = c.expect("le refus", is_message("Binome", "done")).await;
    let texte = m["message"]["text"].as_str().unwrap();
    assert!(texte.contains(" 2 images au plus "), "{texte}");
    // Juste le nombre permis passe.
    c.send(dire("@Œil deux", &[&a, &b])).await;
    let m = c
        .expect("le message", |v| v["message"]["text"] == "@Œil deux")
        .await;
    assert_eq!(m["message"]["images"], json!([a, b]));
    let mut fausse = a.clone();
    fausse["id"] = json!("../project.json");
    c.send(dire("piège", &[&fausse])).await;
    let m = c.expect("le refus", is_message("Binome", "done")).await;
    assert!(
        m["message"]["text"]
            .as_str()
            .unwrap()
            .contains("introuvable")
    );
    // Le type et la taille viennent du disque, pas du client.
    let mut menteuse = a.clone();
    menteuse["mime"] = json!("text/html");
    menteuse["size"] = json!(1);
    menteuse["name"] = json!("../a.png");
    c.send(dire("@Œil ok", &[&menteuse])).await;
    let m = c
        .expect("le message", |v| v["message"]["text"] == "@Œil ok")
        .await;
    assert_eq!(m["message"]["images"], json!([a]));
    // Un message vide sans image reste ignoré.
    c.send(dire("  ", &[])).await;
    c.send(dire("@Œil fin", &[])).await;
    c.expect("le suivant", |v| v["message"]["text"] == "@Œil fin")
        .await;
    let h = e.quiet().await;
    assert!(!texts(&h, "Maître").contains(&"  ".to_string()));
}

#[tokio::test]
async fn images_are_checked_by_content_bounded_and_served_with_the_token() {
    let e = env(two_agents()).await;
    let url = e.images();
    // Le nom et le type annoncé ne comptent pas : le contenu décide.
    let (statut, texte) = e
        .poster(&format!("{url}?nom=x.png"), b"<svg onload='x'></svg>")
        .await;
    assert_eq!(statut, 415);
    assert!(texte.contains("SVG refusée"), "{texte}");
    let (statut, texte) = e.poster(&format!("{url}?nom=x.png"), b"bonjour").await;
    assert_eq!(statut, 415);
    assert!(texte.contains("n'est pas une image"), "{texte}");

    // La taille : le réglage du projet, à l'octet près.
    e.regler_projet(json!({ "imageMaxMb": 1 })).await;
    let mut juste = PNG.to_vec();
    juste.resize(1024 * 1024, 0);
    assert_eq!(e.poster(&url, &juste).await.0, 201);
    juste.push(0);
    let (statut, texte) = e.poster(&url, &juste).await;
    assert_eq!(
        (statut, texte.as_str()),
        (
            413,
            "Image trop lourde : 1 Mo au plus (réglage « Taille d'une image »)."
        )
    );
    // Au-delà de tout réglage possible, le même refus.
    let enorme = vec![0; 21 * 1024 * 1024];
    assert_eq!(e.poster(&url, &enorme).await.0, 413);

    // Servie telle quelle, avec le type reconnu et sans interprétation.
    let image = e.image("a.png").await;
    let chemin = format!("{url}/{}", image["id"].as_str().unwrap());
    let (statut, entetes, corps) = e.requete(reqwest::Method::GET, &chemin, b"").await;
    assert_eq!((statut, corps.as_slice()), (200, PNG));
    assert_eq!(entetes["content-type"], "image/png");
    assert_eq!(entetes["x-content-type-options"], "nosniff");
    // Sans jeton : rien, ni lire ni envoyer.
    for r in [
        http().get(format!("http://{}{chemin}", e.host)),
        http()
            .post(format!("http://{}{url}", e.host))
            .body(PNG.to_vec()),
        http()
            .post(format!("http://{}/api/captures", e.host))
            .body(PNG.to_vec()),
    ] {
        assert_eq!(r.send().await.unwrap().status(), 401);
    }
    let (statut, _, _) = e
        .requete(reqwest::Method::GET, &format!("{url}/absente.png"), b"")
        .await;
    assert_eq!(statut, 404);
    assert_eq!(e.poster("/api/projects/inconnu/images", PNG).await.0, 404);

    // Les réglages effectifs, pour le compositeur.
    let (statut, _, corps) = e.requete(reqwest::Method::GET, &url, b"").await;
    assert_eq!(statut, 200);
    assert_eq!(
        serde_json::from_slice::<Value>(&corps).unwrap(),
        json!({ "maxMb": 1, "maxCount": 8, "clipSeconds": 5, "clipFrames": 4, "shortcut": "Ctrl+Alt+C" })
    );
}

#[tokio::test]
async fn image_settings_are_checked() {
    let e = env(two_agents()).await;
    let mut s = serde_json::to_value(e.state.store().settings().unwrap()).unwrap();
    s["imageMaxMb"] = json!(21);
    let r = http()
        .put(format!("http://{}/api/settings", e.host))
        .header("x-binome-token", TOKEN)
        .json(&s)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 400);
    assert!(r.text().await.unwrap().contains("de 1 à 20"));
}

#[tokio::test]
async fn a_desktop_capture_waits_in_the_composer_of_the_open_project() {
    let e = env_images().await;
    // Personne n'a ouvert de projet : la capture le dit, rien n'est gardé.
    let (statut, texte) = e.poster("/api/captures?nom=ecran.png", PNG).await;
    assert_eq!(statut, 409);
    assert!(texte.contains("Aucun projet ouvert"), "{texte}");

    let mut c = e.join("Maître").await;
    assert_eq!(c.opening, ["welcome", "history", "pending", "binary"]);
    let (statut, texte) = e.poster("/api/captures?nom=ecran.png", PNG).await;
    assert_eq!(statut, 201, "{texte}");
    assert_eq!(
        serde_json::from_str::<Value>(&texte).unwrap(),
        json!({ "projet": "Projet test" })
    );
    let trame = c.expect("la capture", |v| v["type"] == "captures").await;
    let capture = &trame["captures"][0];
    assert_eq!(capture["name"], "ecran.png");
    assert_eq!(capture["mime"], "image/png");

    // Elle n'est ni dans le fil, ni sur le disque, ni chez un agent.
    let h = e.quiet().await;
    assert_eq!(h["messages"], json!([]));
    assert!(!e.data.path().join(&e.project).join("images").exists());

    // Une page rechargée la retrouve.
    let c2 = e.join("Autre").await;
    assert_eq!(
        c2.opening,
        ["welcome", "history", "pending", "captures", "binary"]
    );
    let chemin = format!(
        "/api/projects/{}/captures/{}",
        e.project,
        capture["id"].as_str().unwrap()
    );
    let (statut, entetes, corps) = e.requete(reqwest::Method::GET, &chemin, b"").await;
    assert_eq!((statut, corps.as_slice()), (200, PNG));
    assert_eq!(entetes["content-type"], "image/png");

    // Le compositeur la retire (jointe à un message, ou écartée).
    assert_eq!(
        e.requete(reqwest::Method::DELETE, &chemin, b"").await.0,
        204
    );
    let trame = c
        .expect("la liste vidée", |v| v["type"] == "captures")
        .await;
    assert_eq!(trame["captures"], json!([]));
    assert_eq!(e.requete(reqwest::Method::GET, &chemin, b"").await.0, 404);
    assert_eq!(
        e.requete(reqwest::Method::DELETE, &chemin, b"").await.0,
        404
    );
}

#[tokio::test]
async fn desktop_captures_are_checked_and_bounded() {
    let e = env(two_agents()).await;
    e.regler_projet(json!({ "imageMaxCount": 2, "imageMaxMb": 1 }))
        .await;
    let _c = e.join("Maître").await;
    assert_eq!(e.poster("/api/captures", b"<svg/>").await.0, 415);
    let mut lourde = PNG.to_vec();
    lourde.resize(1024 * 1024 + 1, 0);
    assert_eq!(e.poster("/api/captures", &lourde).await.0, 413);
    for _ in 0..2 {
        assert_eq!(e.poster("/api/captures", PNG).await.0, 201);
    }
    let (statut, texte) = e.poster("/api/captures", PNG).await;
    assert_eq!(statut, 409);
    assert!(texte.contains("2 captures attendent déjà"), "{texte}");
}

#[tokio::test]
async fn a_capture_goes_to_the_project_used_last_or_to_the_named_one() {
    let e = env(two_agents()).await;
    let r: Value = http()
        .post(format!("http://{}/api/projects", e.host))
        .header("x-binome-token", TOKEN)
        .json(&json!({ "name": "Second" }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let second = r["id"].as_str().unwrap().to_string();
    let projet = |texte: String| {
        serde_json::from_str::<Value>(&texte).unwrap()["projet"]
            .as_str()
            .unwrap()
            .to_string()
    };
    let mut premier = e.join("Maître").await;
    let mut deuxieme = Client::join(&e.host, &second, "Maître").await;
    assert_eq!(projet(e.poster("/api/captures", PNG).await.1), "Second");
    // L'humain revient au premier : sa présence bouge.
    premier
        .send(json!({ "type": "presence", "state": { "canvas": "root" } }))
        .await;
    let mut dernier = String::new();
    for _ in 0..50 {
        dernier = projet(e.poster("/api/captures?projet=", PNG).await.1);
        if dernier == "Projet test" {
            break;
        }
        // Libère la place prise dans le second, puis réessaie.
        let t = deuxieme
            .expect("les captures", |v| v["type"] == "captures")
            .await;
        for capture in t["captures"].as_array().unwrap() {
            let chemin = format!(
                "/api/projects/{second}/captures/{}",
                capture["id"].as_str().unwrap()
            );
            e.requete(reqwest::Method::DELETE, &chemin, b"").await;
        }
    }
    assert_eq!(dernier, "Projet test");
    // Au choix : par nom, sans tenir compte de la casse, ou par id.
    let (_, texte) = e.poster("/api/captures?projet=second", PNG).await;
    assert_eq!(projet(texte), "Second");
    let (_, texte) = e
        .poster(&format!("/api/captures?projet={second}"), PNG)
        .await;
    assert_eq!(projet(texte), "Second");
    let (statut, texte) = e.poster("/api/captures?projet=Fantôme", PNG).await;
    assert_eq!(statut, 409);
    assert!(texte.contains("« Fantôme » n'est pas ouvert"), "{texte}");
    // Une page fermée ne reçoit plus rien.
    drop(deuxieme);
    for _ in 0..50 {
        if e.poster(&format!("/api/captures?projet={second}"), PNG)
            .await
            .0
            == 409
            && e.poster("/api/captures?projet=second", PNG)
                .await
                .1
                .contains("n'est pas ouvert")
        {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("la page fermée reçoit encore des captures");
}

#[tokio::test]
async fn an_agent_reading_a_channel_sees_that_images_were_joined() {
    let e = env_mcp(two_agents()).await;
    let mut c = e.join("Maître").await;
    let image = e.image("plan.png").await;
    c.send(dire("voici le plan", &[&image])).await;
    c.expect("la réponse", is_message("Assistant", "done"))
        .await;
    let (lu, _) = e.tool("a2", "lire_canal", json!({ "canal": "fil" })).await;
    assert!(
        lu.contains("Maître : voici le plan (images jointes : plan.png)\n"),
        "{lu}"
    );
}

#[tokio::test]
async fn the_capture_token_only_leaves_captures() {
    let e = env(two_agents()).await;
    let jeton = e.state.jeton_capture();
    // Propre à ce démarrage, impossible à deviner.
    assert_eq!(jeton.len(), 64);
    let avec = |methode: reqwest::Method, chemin: &str| {
        http()
            .request(methode, format!("http://{}{chemin}", e.host))
            .header("x-binome-token", jeton)
            .body(PNG.to_vec())
            .send()
    };
    let _c = e.join("Maître").await;
    let r = avec(reqwest::Method::POST, "/api/captures").await.unwrap();
    assert_eq!(r.status(), 201);
    let r = avec(reqwest::Method::GET, "/api/projects").await.unwrap();
    assert_eq!(r.status(), 401);
}
