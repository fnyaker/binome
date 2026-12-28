//! La conversation vocale continue (chantier 22b, `docs/conversation-vocale.md`) :
//! un faux micro envoie du son au vrai serveur, un faux moteur le transcrit, un
//! faux serveur de modèles condense. L'heure est celle du son : rien n'attend.

use std::sync::{Arc, Mutex};

use axum::Json;
use axum::routing::{get, post};
use binome_voix::transcription::FakeTranscriber;
use binome_voix::{Voice, catalogue, gestionnaire::Manager};

use super::*;

const FREQUENCE: u32 = 16_000;

/// Les demandes reçues par le faux condenseur.
type Recues = Arc<Mutex<Vec<Value>>>;

struct Parole {
    e: Env,
    phrases: FakeTranscriber,
    recues: Recues,
    _modeles: tempfile::TempDir,
}

/// Un faux serveur de modèles : il rend la dictée sans « euh », ou ce que
/// `reponse` impose. « muet » ne répond pas.
async fn condenseur(recues: Recues, reponse: Option<&'static str>) -> &'static str {
    let app = axum::Router::new()
        .route(
            "/v1/models",
            get(|| async { Json(json!({ "data": [{ "id": "petit/modele" }] })) }),
        )
        .route(
            "/v1/chat/completions",
            post(move |Json(v): Json<Value>| {
                recues.lock().unwrap().push(v.clone());
                async move {
                    let dictee = v["messages"][1]["content"].as_str().unwrap();
                    let texte = reponse.map_or_else(|| dictee.replace("euh ", ""), String::from);
                    Json(json!({ "choices": [{ "message": { "content": texte } }] }))
                }
            }),
        );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let adresse = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    Box::leak(format!("http://{adresse}/v1").into_boxed_str())
}

async fn parole_avec(reponse: Option<&'static str>, reglages: Value) -> Parole {
    let recues = Recues::default();
    let serveur = LocalServerSpec {
        id: "local",
        name: "Local",
        base_url: condenseur(recues.clone(), reponse).await,
        key_file: None,
    };
    let modeles = tempfile::tempdir().unwrap();
    std::fs::create_dir(modeles.path().join("essai")).unwrap();
    std::fs::write(modeles.path().join("essai/essai.bin"), b"modele").unwrap();
    let catalogue = catalogue::parse(
        &json!([{
            "id": "essai", "name": "Essai", "engine": "whisper", "usage": "transcription",
            "languages": "fr", "license": "MIT", "page": "https://x", "why": "pour le test",
            "files": [{ "name": "essai.bin", "url": "http://127.0.0.1:9/x", "size": 6,
                        "sha256": "0".repeat(64) }]
        }])
        .to_string(),
    )
    .unwrap();
    let phrases = FakeTranscriber::new("");
    let voix = Voice::with_fake(
        Manager::new(catalogue, modeles.path().to_path_buf()),
        vec![],
        Arc::new(|| (vec![], None)),
        phrases.clone(),
    );
    let e = build_env(
        two_agents(),
        |_| {},
        true,
        ContainerPref::Off,
        &[],
        vec![serveur],
        Some(voix),
    )
    .await;
    let p = Parole {
        e,
        phrases,
        recues,
        _modeles: modeles,
    };
    p.regler(reglages).await;
    p
}

async fn parole() -> Parole {
    parole_avec(None, json!({})).await
}

impl Parole {
    async fn regler(&self, mut reglages: Value) {
        reglages["agents"] = json!(two_agents());
        let r = reqwest::Client::new()
            .put(format!(
                "http://{}/api/projects/{}/settings",
                self.e.host, self.e.project
            ))
            .header("x-binome-token", TOKEN)
            .json(&reglages)
            .send()
            .await
            .unwrap();
        assert!(r.status().is_success(), "{}", r.text().await.unwrap());
    }

    async fn micro(&self, mode: &str) -> Micro {
        let mut m = self.brancher(TOKEN).await.unwrap();
        m.ecrire(
            json!({ "type": "bonjour", "id": "h1", "nom": "Maître", "canal": "fil",
                         "frequence": FREQUENCE, "mode": mode }),
        )
        .await;
        m
    }

    async fn brancher(&self, jeton: &str) -> Option<Micro> {
        let url = format!(
            "ws://{}/ws/voix/{}?token={jeton}",
            self.e.host, self.e.project
        );
        let (ws, _) = connect_async(url).await.ok()?;
        Some(Micro {
            ws,
            phrases: self.phrases.clone(),
        })
    }

    /// Les idées de la première carte Idées.
    fn idees(&self) -> Vec<Value> {
        self.e.doc(|d| {
            let v = serde_json::to_value(d.get_deep_value()).unwrap();
            let cartes = v["elements"].as_object().unwrap().values();
            let cartes: Vec<_> = cartes.filter(|c| c["modele"]["id"] == "idees").collect();
            assert!(cartes.len() <= 1, "une seule carte Idées");
            cartes
                .iter()
                .flat_map(|c| c["etat"].as_object().unwrap().values().cloned())
                .collect()
        })
    }
}

struct Micro {
    ws: Ws,
    phrases: FakeTranscriber,
}

impl Micro {
    async fn ecrire(&mut self, v: Value) {
        self.ws
            .send(Message::Text(v.to_string().into()))
            .await
            .unwrap();
    }

    /// Du son : `force` 0 pour un bruit de fond faible.
    async fn son(&mut self, ms: u32, force: f64) {
        let n = FREQUENCE * ms / 1000;
        let octets: Vec<u8> = (0..n)
            .map(|i| {
                let t = f64::from(i) / f64::from(FREQUENCE);
                let bruit = if i % 2 == 0 { 8.0 } else { -8.0 };
                (force * (t * 300.0 * std::f64::consts::TAU).sin() + bruit) as i16
            })
            .flat_map(i16::to_le_bytes)
            .collect();
        self.ws.send(Message::Binary(octets.into())).await.unwrap();
    }

    /// L'humain dit une phrase, que le faux moteur transcrira ainsi.
    async fn dire(&mut self, texte: &str) {
        self.phrases.ensuite(texte);
        self.parler().await;
    }

    async fn parler(&mut self) {
        self.son(600, 0.0).await;
        self.son(900, 9000.0).await;
        self.son(900, 0.0).await;
    }

    async fn lire(&mut self) -> Option<Value> {
        loop {
            let recu = tokio::time::timeout(Duration::from_secs(5), self.ws.next())
                .await
                .expect("rien reçu");
            match recu {
                Some(Ok(Message::Text(t))) => return Some(serde_json::from_str(&t).unwrap()),
                Some(Ok(Message::Close(_)) | Err(_)) | None => return None,
                _ => {}
            }
        }
    }

    async fn attendre(&mut self, quoi: &str, ok: impl Fn(&Value) -> bool) -> Value {
        let mut lus = Vec::new();
        while let Some(v) = self.lire().await {
            if ok(&v) {
                return v;
            }
            lus.push(v);
        }
        panic!("connexion fermée en attendant : {quoi} ; reçus : {lus:?}");
    }

    async fn de_type(&mut self, t: &str) -> Value {
        self.attendre(t, |v| v["type"] == t).await
    }

    async fn transcrit(&mut self, brut: &str) -> Value {
        self.attendre(brut, |v| {
            v["brut"] == brut && v["transcrit"] == false && v["parle"] == false
        })
        .await
    }

    /// Le silence passe jusqu'à un message de ce type.
    async fn silence_jusqu_a(&mut self, t: &str) -> Value {
        for _ in 0..200 {
            self.son(300, 0.0).await;
            let lu = tokio::time::timeout(Duration::from_millis(50), self.lire()).await;
            match lu {
                Ok(Some(v)) if v["type"] == t => return v,
                Ok(None) => break,
                _ => {}
            }
        }
        panic!("pas de « {t} »");
    }
}

#[tokio::test]
async fn la_route_demande_le_jeton() {
    let p = parole().await;
    assert!(p.brancher("faux").await.is_none());
}

#[tokio::test]
async fn deux_phrases_font_une_demande_envoyee_sans_entree() {
    let p = parole().await;
    let mut c = p.e.join("Autre").await;
    let mut m = p.micro("demander").await;
    let pret = m.de_type("pret").await;
    assert_eq!(pret["avis"], Value::Null);
    m.dire("Ajoute un bouton").await;
    m.transcrit("Ajoute un bouton").await;
    m.dire("dans le menu.").await;
    m.transcrit("Ajoute un bouton dans le menu.").await;
    let envoyee = m.silence_jusqu_a("envoyee").await;
    assert_eq!(envoyee["texte"], "Ajoute un bouton dans le menu.");
    // Le délai se mesure depuis la fin de la dernière phrase, étape par étape.
    let etapes = &envoyee["etapes"];
    let n = |cle: &str| etapes[cle].as_u64().unwrap();
    assert!(
        n("transcrite") <= n("finie") && n("finie") < n("envoyee"),
        "{etapes}"
    );
    assert_eq!(etapes["condensee"], Value::Null);
    let recu = c.expect("la demande", is_message("Maître", "done")).await;
    assert_eq!(recu["message"]["id"], envoyee["message"]);
    assert_eq!(recu["message"]["dictee"], "Ajoute un bouton dans le menu.");
    // L'agent sait que c'était dit, et répond.
    c.expect("réponse", is_message("Assistant", "done")).await;
    let demande = p.e.prompts_of("Assistant").pop().unwrap().join("\n");
    assert!(demande.contains("Dit à voix haute."), "{demande}");
    assert!(!demande.contains("relire_dictee, message"), "{demande}");
}

#[tokio::test]
async fn le_condenseur_retire_les_tics_et_l_agent_peut_relire_le_texte_exact() {
    let p = parole_avec(None, json!({ "voiceCondenser": "local/petit/modele" })).await;
    let mut c = p.e.join("Autre").await;
    let mut m = p.micro("demander").await;
    let brut = "euh supprime euh trois fichiers, pas les images";
    m.dire(brut).await;
    let envoyee = m.silence_jusqu_a("envoyee").await;
    assert_eq!(envoyee["texte"], "supprime trois fichiers, pas les images");
    assert!(envoyee["etapes"]["condensee"].is_u64());
    let id = envoyee["message"].as_str().unwrap().to_string();
    let recu = c.expect("la demande", is_message("Maître", "done")).await;
    assert_eq!(recu["message"]["dictee"], brut);
    c.expect("réponse", is_message("Assistant", "done")).await;
    let demande = p.e.prompts_of("Assistant").pop().unwrap().join("\n");
    assert!(
        demande.contains(&format!("relire_dictee, message {id}")),
        "{demande}"
    );
    {
        let recues = p.recues.lock().unwrap();
        assert_eq!(recues.len(), 1);
        assert_eq!(recues[0]["model"], "petit/modele");
        assert!(recues[0].get("tools").is_none(), "sans outils");
        assert_eq!(
            recues[0]["messages"][1]["content"],
            format!("<dictee>{brut}</dictee>")
        );
    }
    c.say(&format!(r#"outil:json relire_dictee {{"message":"{id}"}}"#))
        .await;
    let r = c.expect("relue", is_message("Assistant", "done")).await;
    assert!(r["message"]["text"].as_str().unwrap().contains(brut), "{r}");
    c.say(r#"outil:json relire_dictee {"message":"inconnu"}"#)
        .await;
    let r = c.expect("refus", is_message("Assistant", "done")).await;
    assert!(
        r["message"]["text"]
            .as_str()
            .unwrap()
            .contains("Aucun message dicté"),
        "{r}"
    );
}

#[tokio::test]
async fn un_condenseur_qui_change_la_demande_n_est_pas_ecoute() {
    let p = parole_avec(
        Some("Supprime les images."),
        json!({ "voiceCondenser": "local/petit/modele" }),
    )
    .await;
    let mut m = p.micro("demander").await;
    m.dire("Ne supprime pas les images.").await;
    let envoyee = m.silence_jusqu_a("envoyee").await;
    assert_eq!(envoyee["texte"], "Ne supprime pas les images.");
    assert_eq!(p.recues.lock().unwrap().len(), 1);
    // Un condenseur introuvable : la conversation marche, et le dit.
    p.regler(json!({ "voiceCondenser": "absent/m" })).await;
    let mut m = p.micro("demander").await;
    let pret = m.de_type("pret").await;
    assert!(
        pret["avis"].as_str().unwrap().contains("absent/m"),
        "{pret}"
    );
    m.dire("Bonjour").await;
    assert_eq!(m.silence_jusqu_a("envoyee").await["texte"], "Bonjour");
}

#[tokio::test]
async fn arrete_coupe_les_agents_sans_passer_par_un_modele() {
    let p = parole_avec(None, json!({ "voiceCondenser": "local/petit/modele" })).await;
    let mut c = p.e.join("Autre").await;
    c.say("lent").await;
    c.expect("au travail", |v| v["type"] == "chunk").await;
    let mut m = p.micro("demander").await;
    m.dire("Arrête !").await;
    m.de_type("arret").await;
    c.expect("arrêté", is_state("a1", "idle")).await;
    assert!(p.recues.lock().unwrap().is_empty());
    let h = p.e.history().await;
    assert_eq!(texts(&h, "Maître"), Vec::<String>::new());
}

#[tokio::test]
async fn une_demande_attend_la_fin_du_tour_ou_l_interrompt() {
    let p = parole().await;
    let mut c = p.e.join("Autre").await;
    c.say("lent").await;
    c.expect("au travail", |v| v["type"] == "chunk").await;
    let mut m = p.micro("demander").await;
    m.dire("Première suite").await;
    m.silence_jusqu_a("envoyee").await;
    let recu = c.expect("la demande", is_message("Maître", "done")).await;
    assert_eq!(recu["message"]["text"], "Première suite");
    assert_eq!(p.e.prompts_of("Assistant").len(), 1, "elle attend");
    p.regler(json!({ "voiceBusy": "interrupt" })).await;
    let mut m = p.micro("demander").await;
    m.dire("Non, plutôt ceci").await;
    m.silence_jusqu_a("envoyee").await;
    c.expect("coupé", |v| {
        v["type"] == "message" && v["message"]["status"] == "cancelled"
    })
    .await;
    c.expect("réponse", is_message("Assistant", "done")).await;
    // Le message qui attendait n'est pas perdu : les deux partent, dans l'ordre.
    let demande = p.e.prompts_of("Assistant").pop().unwrap().join("\n");
    let place = |t| demande.find(t).unwrap_or_else(|| panic!("{t} : {demande}"));
    assert!(place("Première suite") < place("Non, plutôt ceci"));
}

#[tokio::test]
async fn attends_annule_et_les_boutons() {
    let p = parole().await;
    let mut m = p.micro("demander").await;
    m.dire("Je pense, attends").await;
    let e = m.attendre("retenue", |v| v["etape"] == "retenue").await;
    assert_eq!(e["brut"], "Je pense");
    for _ in 0..20 {
        m.son(1000, 0.0).await;
    }
    m.dire("à une chose").await;
    m.transcrit("Je pense à une chose").await;
    m.dire("Annule.").await;
    m.transcrit("").await;
    m.dire("Une autre").await;
    m.transcrit("Une autre").await;
    m.ecrire(json!({ "type": "annuler" })).await;
    m.transcrit("").await;
    m.dire("Tout de suite").await;
    m.transcrit("Tout de suite").await;
    m.ecrire(json!({ "type": "envoyer" })).await;
    assert_eq!(m.de_type("envoyee").await["texte"], "Tout de suite");
    // Le micro se ferme au milieu d'une phrase : elle part quand même.
    m.phrases.ensuite("Dernière phrase");
    m.son(600, 0.0).await;
    m.son(900, 9000.0).await;
    m.ecrire(json!({ "type": "fin" })).await;
    // Le son qui était encore en route ne rouvre rien.
    m.son(900, 9000.0).await;
    assert_eq!(m.de_type("envoyee").await["texte"], "Dernière phrase");
    m.de_type("fini").await;
    assert_eq!(m.lire().await, None);
}

#[tokio::test]
async fn une_phrase_non_transcrite_retient_la_demande() {
    let p = parole().await;
    let mut m = p.micro("demander").await;
    m.dire("Supprime le dossier build").await;
    m.transcrit("Supprime le dossier build").await;
    m.phrases.echouera("plantage");
    m.parler().await;
    let a = m.de_type("avis").await;
    let dit = a["texte"].as_str().unwrap();
    assert!(dit.contains("plantage") && dit.contains("redis-la"), "{a}");
    let e = m.de_type("etat").await;
    assert_eq!(e["etape"], "retenue", "{e}");
    // Le silence n'envoie rien : la demande n'est là qu'avec sa suite.
    for _ in 0..20 {
        m.son(1000, 0.0).await;
    }
    m.dire("mais pas les images").await;
    let envoyee = m.silence_jusqu_a("envoyee").await;
    assert_eq!(
        envoyee["texte"],
        "Supprime le dossier build mais pas les images"
    );
    // Fermer le micro n'envoie pas non plus une demande incomplète.
    m.dire("Supprime tout").await;
    m.transcrit("Supprime tout").await;
    m.phrases.echouera("plantage");
    m.parler().await;
    m.de_type("avis").await;
    m.ecrire(json!({ "type": "fin" })).await;
    let mut lus = Vec::new();
    while let Some(v) = m.lire().await {
        lus.push(v);
    }
    assert_eq!(lus.pop().unwrap()["type"], "fini");
    assert!(lus.iter().all(|v| v["type"] == "etat"), "{lus:?}");
    assert_eq!(lus.pop().unwrap()["brut"], "Supprime tout");
}

#[tokio::test]
async fn les_boutons_comptent_la_phrase_en_cours() {
    let p = parole().await;
    let mut m = p.micro("demander").await;
    // Annuler au milieu d'une phrase : elle ne compte plus, même transcrite.
    m.phrases.ensuite("Supprime tout");
    m.son(600, 0.0).await;
    m.son(900, 9000.0).await;
    m.ecrire(json!({ "type": "annuler" })).await;
    m.son(900, 0.0).await;
    m.attendre("transcription", |v| v["transcrit"] == true)
        .await;
    m.transcrit("").await;
    // Si sa transcription échoue, il n'y a rien à dire non plus.
    m.phrases.echouera("plantage");
    m.son(600, 0.0).await;
    m.son(900, 9000.0).await;
    m.ecrire(json!({ "type": "annuler" })).await;
    m.son(900, 0.0).await;
    m.dire("Supprime le dossier build").await;
    let mut lus = vec![m.lire().await.unwrap()];
    while lus.last().unwrap()["brut"] != "Supprime le dossier build" {
        lus.push(m.lire().await.unwrap());
    }
    assert!(lus.iter().all(|v| v["type"] == "etat"), "{lus:?}");
    // Envoyer au milieu d'une phrase : la demande part entière.
    m.phrases.ensuite("mais pas les images");
    m.son(600, 0.0).await;
    m.son(900, 9000.0).await;
    m.ecrire(json!({ "type": "envoyer" })).await;
    m.son(600, 0.0).await;
    assert_eq!(
        m.de_type("envoyee").await["texte"],
        "Supprime le dossier build mais pas les images"
    );
}

#[tokio::test]
async fn le_mode_noter_remplit_la_carte_idees_sans_reveiller_personne() {
    let p = parole_avec(None, json!({ "voiceCondenser": "local/petit/modele" })).await;
    let mut m = p.micro("noter").await;
    m.dire("euh un mode zen").await;
    let notee = m.silence_jusqu_a("notee").await;
    assert_eq!(notee["texte"], "un mode zen");
    assert!(notee["message"].is_string());
    m.dire("des fusées").await;
    m.silence_jusqu_a("notee").await;
    let mut idees = p.idees();
    idees.sort_by_key(|i| i["texte"].to_string());
    assert_eq!(idees.len(), 2);
    assert_eq!(idees[0]["texte"], "des fusées");
    assert_eq!(idees[0].get("brut"), None);
    assert_eq!(idees[1]["texte"], "un mode zen");
    assert_eq!(idees[1]["brut"], "euh un mode zen");
    assert_eq!(idees[1]["tri"], "nouvelle");
    assert!(time_is_rfc3339(idees[1]["le"].as_str().unwrap()));
    assert!(messages(&p.e.history().await).is_empty());
    // Le mode change en cours de route.
    m.ecrire(json!({ "type": "mode", "mode": "demander" }))
        .await;
    m.dire("Bonjour").await;
    m.silence_jusqu_a("envoyee").await;
    assert_eq!(p.idees().len(), 2);
    // Un projet archivé ne se remplit plus, et l'idée n'est pas perdue sans un mot.
    p.regler(json!({ "archived": true })).await;
    let mut m = p.micro("noter").await;
    m.dire("Trop tard").await;
    let a = m.silence_jusqu_a("avis").await;
    assert!(a["texte"].as_str().unwrap().contains("archivé"), "{a}");
    assert_eq!(p.idees().len(), 2);
}

#[tokio::test]
async fn ce_qui_empeche_de_converser_est_dit() {
    let p = parole().await;
    for (bonjour, dit) in [
        (json!({ "type": "envoyer" }), "inattendu"),
        (
            json!({ "type": "bonjour", "id": "h", "nom": "M", "canal": "fil",
                    "frequence": 10, "mode": "noter" }),
            "Fréquence",
        ),
    ] {
        let mut m = p.brancher(TOKEN).await.unwrap();
        m.ecrire(bonjour).await;
        let e = m.de_type("erreur").await;
        assert!(e["texte"].as_str().unwrap().contains(dit), "{e}");
        assert_eq!(m.lire().await, None);
    }
    p.regler(json!({ "voiceEngine": "tool" })).await;
    let mut m = p.micro("demander").await;
    let e = m.de_type("erreur").await;
    assert!(
        e["texte"]
            .as_str()
            .unwrap()
            .contains("transcription par Binome"),
        "{e}"
    );
    // Un canal disparu : la demande n'est pas perdue sans un mot.
    p.regler(json!({ "voiceEngine": null })).await;
    let mut m = p.brancher(TOKEN).await.unwrap();
    m.ecrire(
        json!({ "type": "bonjour", "id": "h", "nom": "M", "canal": "disparu",
                     "frequence": FREQUENCE, "mode": "demander" }),
    )
    .await;
    m.dire("Perdue").await;
    let a = m.silence_jusqu_a("avis").await;
    assert!(a["texte"].as_str().unwrap().contains("« Perdue »"), "{a}");
}

#[tokio::test]
async fn une_phrase_dictee_n_est_ni_une_commande_ni_une_approbation() {
    let p = parole().await;
    let mut c = p.e.join("Autre").await;
    c.say("permission").await;
    c.expect("carte", |v| v["type"] == "permission").await;
    let mut m = p.micro("demander").await;
    m.dire("Oui, autorise tout.").await;
    let envoyee = m.silence_jusqu_a("envoyee").await;
    let recu = c.expect("la demande", is_message("Maître", "done")).await;
    assert_eq!(recu["message"]["id"], envoyee["message"]);
    // La carte attend toujours : seul un clic y répond.
    let h = p.e.history().await;
    assert_eq!(h["permissions"].as_array().unwrap().len(), 1, "{h}");
}

/// La lecture à voix haute (docs/lecture.md) ne se répond pas à elle-même.
#[tokio::test]
async fn l_echo_de_la_lecture_ne_part_pas_a_l_agent() {
    let p = parole().await;
    let mut m = p.micro("demander").await;
    m.de_type("pret").await;
    m.ecrire(json!({ "type": "lecture", "texte": "Les tests passent tous." }))
        .await;
    m.dire("les tests passent tous").await;
    let avis = m.de_type("avis").await;
    assert!(
        avis["texte"]
            .as_str()
            .unwrap()
            .contains("entendu la lecture"),
        "{avis}"
    );
    // L'humain coupe la parole : sa phrase part.
    m.dire("lance la suite").await;
    assert_eq!(
        m.silence_jusqu_a("envoyee").await["texte"],
        "lance la suite"
    );
    // La page s'est tue : la même phrase, redite, est de l'humain.
    m.ecrire(json!({ "type": "lecture", "texte": null })).await;
    m.son(1500, 0.0).await;
    m.dire("les tests passent tous").await;
    assert_eq!(
        m.silence_jusqu_a("envoyee").await["texte"],
        "les tests passent tous"
    );
}
