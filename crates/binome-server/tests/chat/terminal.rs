//! La carte Terminal (`docs/terminal.md`) : où elle s'ouvre, ce que l'humain y
//! tape, sa reprise, sa fermeture, et qui n'y a pas droit.

use super::securite::emergency;
use super::*;

/// Une page devant une carte Terminal.
struct Page {
    ws: Ws,
    texte: String,
    /// Le dernier état annoncé.
    terminal: Value,
    /// Combien de fois elle est repartie de zéro.
    rejoues: u32,
}

impl Page {
    /// Lit jusqu'à ce que `ok` convienne.
    async fn attendre(&mut self, quoi: &str, ok: impl Fn(&Page) -> bool) {
        let lire = async {
            while !ok(self) {
                match self.ws.next().await {
                    Some(Ok(Message::Binary(b))) => {
                        self.texte.push_str(&String::from_utf8_lossy(&b));
                    }
                    Some(Ok(Message::Text(t))) => {
                        let v: Value = serde_json::from_str(&t).unwrap();
                        match v["t"].as_str().unwrap() {
                            "rejoue" => {
                                self.texte.clear();
                                self.rejoues += 1;
                            }
                            "etat" => self.terminal = v["terminal"].clone(),
                            autre => assert_eq!(autre, "direct"),
                        }
                    }
                    Some(Ok(_)) => {}
                    fin => panic!("{quoi} : {fin:?}"),
                }
            }
        };
        let vu = tokio::time::timeout(Duration::from_secs(15), lire).await;
        let fin = self.texte.len().saturating_sub(2000);
        let fin = String::from_utf8_lossy(&self.texte.as_bytes()[fin..]);
        assert!(vu.is_ok(), "{quoi} : {} {fin}", self.terminal);
    }

    async fn lire(&mut self, mot: &str) {
        self.attendre(mot, |p| p.texte.contains(mot)).await;
    }

    async fn phase(&mut self, voulue: &str) {
        self.attendre(voulue, |p| p.terminal["phase"] == voulue)
            .await;
    }

    async fn taper(&mut self, texte: &str) {
        let octets = texte.as_bytes().to_vec();
        self.ws.send(Message::Binary(octets.into())).await.unwrap();
    }
}

impl Env {
    async fn carte_terminal(&self) -> String {
        let args = json!({ "titre": "Terminal", "manifeste": { "terminal": true }, "html": "" });
        second_word(&self.ok("a1", "creer_carte", args).await)
    }

    fn route_terminal(&self, carte: &str) -> String {
        format!("/api/projects/{}/terminal/{carte}", self.project)
    }

    async fn terminal_avec(
        &self,
        jeton: &str,
        methode: &str,
        carte: &str,
        corps: Value,
    ) -> (u16, String) {
        let r = http()
            .request(
                methode.parse().unwrap(),
                format!("http://{}{}", self.host, self.route_terminal(carte)),
            )
            .header("x-binome-token", jeton)
            .json(&corps)
            .send()
            .await
            .unwrap();
        (r.status().as_u16(), r.text().await.unwrap())
    }

    async fn terminal(&self, methode: &str, carte: &str, corps: Value) -> (u16, String) {
        self.terminal_avec(TOKEN, methode, carte, corps).await
    }

    async fn lieux(&self, carte: &str) -> Value {
        let (code, texte) = self.terminal("GET", carte, json!(null)).await;
        assert_eq!(code, 200, "{texte}");
        serde_json::from_str(&texte).unwrap()
    }

    fn adresse_ws(&self, carte: &str, jeton: &str) -> String {
        format!(
            "ws://{}/ws/projects/{}/terminal/{carte}?token={jeton}",
            self.host, self.project
        )
    }

    async fn page_terminal(&self, carte: &str) -> Page {
        let (ws, _) = connect_async(self.adresse_ws(carte, TOKEN)).await.unwrap();
        Page {
            ws,
            texte: String::new(),
            terminal: json!("rien"),
            rejoues: 0,
        }
    }

    fn permettre_le_pc(&self, oui: bool) {
        let store = self.state.store();
        let mut s = store.settings().unwrap();
        s.terminal_pc = oui;
        store.save_settings(&s).unwrap();
    }

    fn audit_des_terminaux(&self) -> Vec<(String, String)> {
        let j = self.state.store().journal(&self.project).unwrap();
        let mut l: Vec<_> = j
            .audit_entries(&Default::default())
            .unwrap()
            .into_iter()
            .filter(|a| a.action.starts_with("Terminal"))
            .map(|a| (a.action, a.detail))
            .collect();
        l.sort();
        l
    }
}

fn dans(sorte: &str) -> Value {
    json!({ "lieu": { "sorte": sorte }, "cols": 80, "rows": 24 })
}

#[tokio::test]
async fn on_the_pc_only_with_the_setting_and_a_clear_yes() {
    let e = env(two_agents()).await;
    let carte = e.carte_terminal().await;
    let lieux = e.lieux(&carte).await;
    assert_eq!(
        lieux,
        json!({ "conteneur": false, "raison": null, "agents": [], "pc": false })
    );
    // Sans conteneur, celui du projet n'existe pas : jamais le PC à la place.
    let (code, non) = e.terminal("POST", &carte, dans("projet")).await;
    assert_eq!(
        (code, non.contains("pas de conteneur")),
        (409, true),
        "{non}"
    );
    let mut page = e.page_terminal(&carte).await;
    page.attendre("rien d'ouvert", |p| p.terminal.is_null())
        .await;
    let mut oui = dans("pc");
    oui["accord"] = json!(true);
    let (code, non) = e.terminal("POST", &carte, oui.clone()).await;
    assert_eq!((code, non.contains("coupés")), (409, true), "{non}");
    e.permettre_le_pc(true);
    assert_eq!(e.lieux(&carte).await["pc"], true);
    let (code, non) = e.terminal("POST", &carte, dans("pc")).await;
    assert_eq!((code, non.contains("confirme-le")), (409, true), "{non}");
    assert_eq!(e.terminal("POST", &carte, oui.clone()).await.0, 204);
    let (code, deux) = e.terminal("POST", &carte, oui).await;
    assert_eq!((code, deux.contains("déjà")), (409, true), "{deux}");

    // La page déjà là le voit s'ouvrir ; il est dans le dossier du projet.
    page.phase("ouvert").await;
    assert_eq!(page.terminal["nom"], "Sur ce PC");
    page.taper("echo ici-$((40+2)); pwd; stty size\n").await;
    page.lire("ici-42").await;
    page.lire(e.travail().to_str().unwrap()).await;
    page.lire("24 80").await;
    let grand = json!({ "cols": 120, "rows": 40 }).to_string();
    page.ws.send(Message::Text(grand.into())).await.unwrap();
    page.taper("stty size\n").await;
    page.lire("40 120").await;
    assert_eq!(page.rejoues, 1, "rien ne lui a manqué");

    // Rechargée, la page retrouve le même terminal et ce qui s'y est dit.
    drop(page);
    let mut page = e.page_terminal(&carte).await;
    page.lire("ici-42").await;
    page.taper("echo encore-$((1+1))\n").await;
    page.lire("encore-2").await;

    // Le réglage coupé, il se ferme.
    e.put_project(json!({ "agents": two_agents(), "terminalPc": false }))
        .await;
    page.phase("fini").await;
    assert_eq!(
        e.audit_des_terminaux(),
        [
            ("Terminal fermé", "Sur ce PC"),
            ("Terminal ouvert", "Sur ce PC"),
        ]
        .map(|(a, d)| (a.to_string(), d.to_string()))
    );
}

#[tokio::test]
async fn a_page_too_late_starts_again_from_what_is_kept() {
    let e = env(two_agents()).await;
    e.permettre_le_pc(true);
    let carte = e.carte_terminal().await;
    let mut oui = dans("pc");
    oui["accord"] = json!(true);
    assert_eq!(e.terminal("POST", &carte, oui).await.0, 204);
    let mut page = e.page_terminal(&carte).await;
    page.phase("ouvert").await;
    // Bien plus que ce que gardent le terminal et la connexion.
    page.taper("head -c 40000000 /dev/zero | tr '\\0' x; touch ecrit; echo fin-$((40+2))\n")
        .await;
    let ecrit = e.travail().join("ecrit");
    let attente = async {
        while !ecrit.exists() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    let ecrit = tokio::time::timeout(Duration::from_secs(15), attente).await;
    assert!(ecrit.is_ok(), "le terminal n'attend pas la page");
    page.attendre("la suite", |p| p.rejoues > 1).await;
    page.lire("fin-42").await;
}

#[tokio::test]
async fn in_the_container_of_the_project_until_the_emergency_stop() {
    let e = env_container(two_agents(), ContainerPref::Auto, &["podman"]).await;
    let carte = e.carte_terminal().await;
    let lieux = e.lieux(&carte).await;
    assert_eq!(
        (&lieux["conteneur"], &lieux["pc"]),
        (&json!(true), &json!(false))
    );
    assert_eq!(e.terminal("POST", &carte, dans("projet")).await.0, 204);
    let mut page = e.page_terminal(&carte).await;
    page.phase("ouvert").await;
    assert_eq!(page.terminal["lieu"], json!({ "sorte": "projet" }));
    page.taper("echo ici-$((40+2)) > temoin; cat temoin\n")
        .await;
    page.lire("ici-42").await;
    assert!(e.travail().join("temoin").exists());
    let run = e.engine_calls_starting("podman run").pop().unwrap();
    let label = format!("--label fr.binome.projet={}", e.project);
    for mot in [
        "run --rm -i -t --init",
        &label,
        "--network none",
        "-w /projet",
    ] {
        assert!(run.contains(mot), "{mot} : {run}");
    }
    emergency(&e, json!({ "project": e.project })).await;
    page.phase("fini").await;
    let nom = run.split_whitespace().nth(7).unwrap().to_string();
    let retrait = format!("podman rm -f {nom}");
    e.wait_for_call("retiré", &retrait).await;

    // L'humain l'a fermé lui-même : la carte repart de rien.
    assert_eq!(e.terminal("POST", &carte, dans("projet")).await.0, 204);
    page.phase("ouvert").await;
    page.taper("exit 7\n").await;
    page.phase("fini").await;
    assert_eq!(page.terminal["code"], 7);
    assert_eq!(e.terminal("DELETE", &carte, json!(null)).await.0, 204);
    page.attendre("plus rien", |p| p.terminal.is_null()).await;
}

#[tokio::test]
async fn in_the_container_of_a_working_agent() {
    let e = env_container(two_agents(), ContainerPref::Auto, &["podman"]).await;
    let carte = e.carte_terminal().await;
    let chez = json!({ "lieu": { "sorte": "agent", "id": "a1" }, "cols": 80, "rows": 24 });
    let (code, non) = e.terminal("POST", &carte, chez.clone()).await;
    assert_eq!(
        (code, non.contains("pas de conteneur")),
        (409, true),
        "{non}"
    );
    let mut c = e.join("Maître").await;
    c.say("bonjour").await;
    c.expect("réponse", is_message("Assistant", "done")).await;
    assert_eq!(
        e.lieux(&carte).await["agents"],
        json!([{ "id": "a1", "nom": "Assistant" }])
    );
    assert_eq!(e.terminal("POST", &carte, chez).await.0, 204);
    let mut page = e.page_terminal(&carte).await;
    page.phase("ouvert").await;
    assert_eq!(page.terminal["nom"], "Conteneur de Assistant");
    page.taper("echo ici-$((40+2))\n").await;
    page.lire("ici-42").await;
    assert_eq!(e.terminal("DELETE", &carte, json!(null)).await.0, 204);
    let fin = |c: &String| c.contains("podman exec -i -w") && c.contains("kill -KILL");
    for _ in 0..200 {
        if e.engine_calls().iter().any(fin) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("rien ne le ferme dans le conteneur");
}

#[tokio::test]
async fn a_resting_thread_keeps_its_container_while_a_terminal_is_open() {
    let e = env_container(two_agents(), ContainerPref::Auto, &["podman"]).await;
    let carte = e.carte_terminal().await;
    let mut c = e.join("Maître").await;
    let fil = c.open_channel(Some("Revue"), &["a1"]).await;
    let fil = fil["id"].as_str().unwrap();
    c.say_in(fil, "bonjour").await;
    c.expect("réponse", is_message("Assistant", "done")).await;
    e.quiet().await;
    let id = format!("a1@{fil}");
    let la = json!([{ "id": id, "nom": "Assistant (Revue)" }]);
    assert_eq!(e.lieux(&carte).await["agents"], la);
    let chez = json!({ "lieu": { "sorte": "agent", "id": id }, "cols": 80, "rows": 24 });
    assert_eq!(e.terminal("POST", &carte, chez).await.0, 204);
    e.page_terminal(&carte).await.phase("ouvert").await;
    let salle = e.state.room(&e.project).unwrap();
    let fermer = || salle.chat().fermer_les_sessions_au_repos(Duration::ZERO);
    fermer();
    assert_eq!(e.lieux(&carte).await["agents"], la);
    // Le terminal fermé, plus rien ne la retient.
    assert_eq!(e.terminal("DELETE", &carte, json!(null)).await.0, 204);
    for _ in 0..200 {
        fermer();
        if e.lieux(&carte).await["agents"] == json!([]) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("sa session reste ouverte");
}

#[tokio::test]
async fn neither_an_agent_nor_any_card_opens_one() {
    let e = env_container(two_agents(), ContainerPref::Auto, &["podman"]).await;
    let carte = e.carte_terminal().await;
    // Le jeton que reçoit l'agent ne mène pas aux terminaux.
    let mut c = e.join("Maître").await;
    c.say("bonjour").await;
    c.expect("réponse", is_message("Assistant", "done")).await;
    let sien = e.sessions()[0]["mcpServers"][0]["args"][1].clone();
    let sien = sien.as_str().unwrap();
    for methode in ["GET", "POST", "DELETE"] {
        let r = e.terminal_avec(sien, methode, &carte, dans("projet"));
        assert_eq!(r.await.0, 401, "{methode}");
    }
    assert!(connect_async(e.adresse_ws(&carte, sien)).await.is_err());

    // Une autre carte n'est pas un terminal.
    let args = json!({ "titre": "Autre", "html": "<p>x</p>" });
    let autre = second_word(&e.ok("a1", "creer_carte", args).await);
    for id in [&autre, "inconnue"] {
        let (code, non) = e.terminal("POST", id, dans("projet")).await;
        assert_eq!((code, non.contains("carte Terminal")), (409, true), "{non}");
    }

    // La carte supprimée, son terminal se ferme ; archivé, aucun ne s'ouvre.
    assert_eq!(e.terminal("POST", &carte, dans("projet")).await.0, 204);
    let mut page = e.page_terminal(&carte).await;
    page.phase("ouvert").await;
    super::securite::app_approval(&e, "delete", "auto");
    e.ok("a1", "supprimer_element", json!({ "id": carte }))
        .await;
    page.attendre("plus rien", |p| p.terminal.is_null()).await;
    let carte = e.carte_terminal().await;
    assert_eq!(e.terminal("POST", &carte, dans("projet")).await.0, 204);
    let mut page = e.page_terminal(&carte).await;
    page.phase("ouvert").await;
    e.archiver().await;
    page.phase("fini").await;
    let (code, non) = e.terminal("POST", &carte, dans("projet")).await;
    assert_eq!((code, non.contains("lecture seule")), (409, true), "{non}");
}
