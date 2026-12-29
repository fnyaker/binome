//! La carte Image (docs/images.md) : les routes, de faux services d'images qui
//! parlent comme OpenAI et Gemini, les scripts dans le faux moteur de
//! conteneurs, et les outils des agents.

use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::IntoResponse;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use binome_images::{Format, RgbaImage};

use super::fichiers::json_de;
use super::fils::fil;
use super::securite::app_approval;
use super::*;

const CLE: &str = "sk-images-0123456789";
/// La plus lourde réponse d'un service que Binome lit.
const MAX_REPONSE: usize = 72 * 1024 * 1024;
const ROUGE: [u8; 4] = [220, 30, 30, 255];
const BLEU: [u8; 4] = [20, 60, 200, 255];

fn png(l: u32, h: u32, couleur: [u8; 4]) -> Vec<u8> {
    let image = RgbaImage::from_pixel(l, h, couleur.into());
    binome_images::ecrire(&image, None, Format::Png).unwrap()
}

fn lue(octets: &[u8]) -> RgbaImage {
    binome_images::lire(octets).unwrap().image
}

// --- Le faux service d'images -------------------------------------------------

/// Une demande reçue : la route, les en-têtes, le corps.
type Recue = (String, HeaderMap, Vec<u8>);

#[derive(Clone)]
struct Peintre {
    recues: Arc<Mutex<Vec<Recue>>>,
    port: u16,
}

impl Peintre {
    async fn ouvrir() -> Peintre {
        let port = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let p = Peintre {
            recues: Arc::default(),
            port: port.local_addr().unwrap().port(),
        };
        let app = Router::new().fallback(repondre).with_state(p.clone());
        tokio::spawn(async move { axum::serve(port, app).await.unwrap() });
        p
    }

    fn adresse(&self) -> String {
        format!("http://127.0.0.1:{}/v1", self.port)
    }

    fn recues(&self) -> Vec<Recue> {
        self.recues.lock().unwrap().clone()
    }

    fn routes(&self) -> Vec<String> {
        self.recues().into_iter().map(|(r, ..)| r).collect()
    }
}

fn contient(corps: &[u8], mot: &str) -> bool {
    corps.windows(mot.len()).any(|f| f == mot.as_bytes())
}

/// Il peint tout en rouge ; un mot de la description change sa réponse.
async fn repondre(
    State(p): State<Peintre>,
    uri: Uri,
    entetes: HeaderMap,
    corps: Bytes,
) -> axum::response::Response {
    let route = uri.path().to_string();
    let recue = (uri.to_string(), entetes, corps.to_vec());
    p.recues.lock().unwrap().push(recue);
    let dit = |v: Value| axum::Json(v).into_response();
    let mot = |m: &str| contient(&corps, m);
    let rouge = STANDARD.encode(png(256, 256, ROUGE));
    if mot("lentement") {
        tokio::time::sleep(Duration::from_millis(600)).await;
    }
    // Une réponse de cette taille au juste, avec une image dedans.
    let pleine = |taille: usize| {
        let debut = format!(r#"{{"data":[{{"b64_json":"{rouge}"}}],"bourre":""#);
        let bourre = "x".repeat(taille - debut.len() - 2);
        format!(r#"{debut}{bourre}"}}"#).into_response()
    };
    match route.as_str() {
        "/v1/images/generations" if mot("juste assez") => pleine(MAX_REPONSE),
        "/v1/images/generations" if mot("bien trop") => pleine(MAX_REPONSE + 1024 * 1024),
        "/v1/images/generations" if mot("code 401") => StatusCode::UNAUTHORIZED.into_response(),
        "/v1/images/generations" if mot("code 403") => StatusCode::FORBIDDEN.into_response(),
        "/v1/images/generations" if mot("code 429") => {
            StatusCode::TOO_MANY_REQUESTS.into_response()
        }
        "/v1/images/generations" if mot("code 500") => {
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
        "/v1/models" => dit(json!({
            "data": [{ "id": "peintre" }, { "id": "bavard" }],
            "models": [{ "name": "models/nano-banana" }, { "name": "models/bavard" }]
        })),
        "/v1/dessin.png" => png(64, 32, BLEU).into_response(),
        "/v1/images/generations" | "/v1/images/edits" if mot("interdit") => (
            StatusCode::BAD_REQUEST,
            axum::Json(json!({ "error": { "message": format!("Refus pour {CLE}") } })),
        )
            .into_response(),
        "/v1/images/generations" if mot("ailleurs") => {
            (StatusCode::FOUND, [("location", "http://127.0.0.1:1/vole")]).into_response()
        }
        "/v1/images/generations" if mot("autre site") => {
            dit(json!({ "data": [{ "url": "http://127.0.0.1:1/dessin.png" }] }))
        }
        "/v1/images/generations" if mot("par adresse") => {
            dit(json!({ "data": [{ "url": format!("{}/dessin.png", p.adresse()) }] }))
        }
        "/v1/images/generations" if mot("rien") => dit(json!({ "data": [] })),
        "/v1/images/generations" if mot("charabia") => {
            dit(json!({ "data": [{ "b64_json": STANDARD.encode("pas une image") }] }))
        }
        "/v1/images/generations" | "/v1/images/edits" => {
            dit(json!({ "data": [{ "b64_json": rouge }] }))
        }
        "/v1/interactions" if mot("interdit") => dit(json!({
            "steps": [{ "type": "model_output", "content": [{ "type": "text", "text": "Je ne peux pas." }] }]
        })),
        "/v1/interactions" => dit(json!({
            "steps": [{ "type": "model_output", "content": [
                { "type": "text", "text": "Voilà" },
                { "type": "image", "mime_type": "image/png", "data": rouge }
            ] }]
        })),
        _ => (StatusCode::NOT_FOUND, "page introuvable").into_response(),
    }
}

// --- Le projet ----------------------------------------------------------------

impl Env {
    async fn retouches(&self, methode: &str, reste: &str, corps: Value) -> (u16, String) {
        let url = format!(
            "http://{}/api/projects/{}/images/{reste}",
            self.host, self.project
        );
        self.demander_images(methode, url, corps).await
    }

    async fn modeles_images(&self, methode: &str, reste: &str, corps: Value) -> (u16, String) {
        let url = format!("http://{}/api/images/{reste}", self.host);
        self.demander_images(methode, url, corps).await
    }

    async fn demander_images(&self, methode: &str, url: String, corps: Value) -> (u16, String) {
        let r = http()
            .request(methode.parse().unwrap(), url)
            .header("x-binome-token", TOKEN)
            .json(&corps)
            .send()
            .await
            .unwrap();
        (r.status().as_u16(), r.text().await.unwrap())
    }

    /// Une demande acceptée, en JSON.
    async fn image_ok(&self, reste: &str, corps: Value) -> Value {
        let (s, t) = self.retouches("POST", reste, corps).await;
        assert_eq!(s, 200, "{reste} : {t}");
        json_de(&t)
    }

    /// Règle ces modèles : `(id, sorte, adresse)`.
    fn regler_modeles(&self, modeles: &[(&str, &str, &str)]) {
        let liste: Vec<Value> = modeles
            .iter()
            .map(|(id, sorte, adresse)| {
                json!({ "id": id, "nom": id.to_uppercase(), "sorte": sorte, "adresse": adresse, "modele": "peintre" })
            })
            .collect();
        let mut settings = self.state.store().settings().unwrap();
        settings.image_models = serde_json::from_value(json!(liste)).unwrap();
        self.state.store().save_settings(&settings).unwrap();
    }

    async fn carte_image(&self, parametres: Value) -> String {
        let args = json!({ "modele": "image", "titre": "Image", "parametres": parametres });
        second_word(&self.ok("a1", "creer_carte", args).await)
    }

    fn image_ecrite(&self, chemin: &str) -> Vec<u8> {
        std::fs::read(self.travail().join(chemin)).unwrap_or_else(|e| panic!("{chemin} : {e}"))
    }

    fn est_la(&self, chemin: &str) -> bool {
        self.travail().join(chemin).exists()
    }

    async fn travaux(&self) -> Vec<Value> {
        let (s, t) = self.retouches("GET", "travaux", json!({})).await;
        assert_eq!(s, 200, "{t}");
        json_de(&t)["travaux"].as_array().unwrap().clone()
    }

    /// L'outil d'un agent, et l'image qu'il rend.
    async fn outil_image(&self, agent: &str, nom: &str, args: Value) -> (String, RgbaImage) {
        let r = self
            .rpc(
                agent,
                json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call",
                        "params": { "name": nom, "arguments": args } }),
            )
            .await;
        let contenu = &r["result"]["content"];
        assert_eq!(r["result"]["isError"], false, "{r}");
        assert_eq!(contenu[1]["mimeType"], "image/png");
        let image = STANDARD
            .decode(contenu[1]["data"].as_str().unwrap())
            .unwrap();
        (contenu[0]["text"].as_str().unwrap().into(), lue(&image))
    }
}

/// Le message d'un travail qui a fini, bien ou mal.
fn est_fini(v: &Value) -> bool {
    v["type"] == "imageTravail" && v["travail"]["etat"] != "encours"
}

/// Un projet, son peintre local, et une image bleue de 400 × 200.
async fn atelier() -> (Env, Peintre, Client) {
    let e = env(two_agents()).await;
    e.memory_vault();
    let p = Peintre::ouvrir().await;
    e.regler_modeles(&[("local", "openai", &p.adresse())]);
    e.ecrire_fichier("photos/a.png", png(400, 200, BLEU));
    let c = e.join("Maître").await;
    (e, p, c)
}

// --- Les outils exacts ----------------------------------------------------------

#[tokio::test]
async fn a_stack_is_previewed_then_saved_beside_or_over() {
    let (e, _, _c) = atelier().await;
    let pile = json!([
        { "op": "recadrer", "zone": [0, 0, 0.5, 1] },
        { "op": "cacher", "zone": [0, 0, 1, 0.5], "couleur": "#ff0000" }
    ]);
    let url = format!("http://{}/api/projects/{}/images/apercu", e.host, e.project);
    let corps = json!({ "chemin": "photos/a.png", "operations": pile, "cote": 100 });
    for _ in 0..2 {
        let r = http()
            .post(&url)
            .header("x-binome-token", TOKEN)
            .json(&corps)
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 200);
        let h = r.headers().clone();
        assert_eq!(h["content-type"], "image/png");
        assert_eq!(h["cache-control"], "no-store");
        assert_eq!(
            (&h["x-image-largeur"], &h["x-image-hauteur"]),
            (&h["x-image-hauteur"], &h["x-image-largeur"])
        );
        assert_eq!(h["x-image-largeur"], "200");
        let vue = lue(&r.bytes().await.unwrap());
        assert_eq!(vue.dimensions(), (100, 100), "réduite");
        assert_eq!(vue.get_pixel(50, 10).0, [255, 0, 0, 255]);
        assert_eq!(vue.get_pixel(50, 90).0, BLEU);
    }
    assert_eq!(
        std::fs::read_dir(e.travail().join("photos"))
            .unwrap()
            .count(),
        1
    );

    // À côté : un nom libre, puis le suivant.
    let copie = json!({ "chemin": "photos/a.png", "operations": pile, "vers": "", "nom": "Zoé" });
    let fait = e.image_ok("enregistrer", copie.clone()).await;
    assert_eq!(fait["chemin"], "photos/a-2.png");
    assert_eq!(
        (&fait["largeur"], &fait["hauteur"]),
        (&json!(200), &json!(200))
    );
    let infos = e.code_get("infos?chemin=photos/a-2.png").await;
    assert_eq!(
        infos["empreinte"], fait["empreinte"],
        "la même empreinte partout"
    );
    let fait = e.image_ok("enregistrer", copie).await;
    assert_eq!(fait["chemin"], "photos/a-3.png");
    let versions = e.versions().await;
    assert!(
        versions[0].starts_with("Zoé : Crée a-3.png"),
        "{versions:?}"
    );

    // Par-dessus : seulement si le fichier n'a pas changé.
    let base = e.code_get("infos?chemin=photos/a.png").await["empreinte"].clone();
    let mut dessus = json!({ "chemin": "photos/a.png", "operations": pile, "vers": "photos/a.png", "base": base, "nom": "Zoé" });
    let fait = e.image_ok("enregistrer", dessus.clone()).await;
    assert_eq!(fait["chemin"], "photos/a.png");
    assert_eq!(
        lue(&e.image_ecrite("photos/a.png")).dimensions(),
        (200, 200)
    );
    let (s, t) = e.retouches("POST", "enregistrer", dessus.clone()).await;
    assert_eq!(s, 409, "{t}");
    dessus["base"] = json!(null);
    let (s, t) = e.retouches("POST", "enregistrer", dessus).await;
    assert_eq!(
        (s, t.as_str()),
        (409, "« photos/a.png » existe déjà : choisis un autre nom.")
    );

    // Un autre format, d'après le nom.
    let jpeg =
        json!({ "chemin": "photos/a.png", "operations": [], "vers": "b/a.jpg", "qualite": 40 });
    e.image_ok("enregistrer", jpeg).await;
    assert!(e.image_ecrite("b/a.jpg").starts_with(&[0xff, 0xd8]));
}

#[tokio::test]
async fn what_cannot_be_read_or_written_is_refused() {
    let (e, _, _c) = atelier().await;
    e.ecrire_fichier("notes.txt", "x");
    e.ecrire_fichier("notes.png", "x");
    for (corps, statut, dit) in [
        (json!({ "chemin": "absent.png" }), 404, "introuvable"),
        (json!({ "chemin": "notes.png" }), 400, "n'est pas une image"),
        (json!({ "chemin": "../a.png" }), 400, "« .. » est refusé"),
        (
            json!({ "chemin": "photos/a.png", "operations": [{ "op": "rever" }] }),
            400,
            "Opération 1",
        ),
        (
            json!({ "chemin": "photos/a.png", "vers": "a.gif" }),
            400,
            "",
        ),
        (
            json!({ "chemin": "photos/a.png", "vers": ".git/a.png" }),
            403,
            ".git",
        ),
        (
            json!({ "chemin": "photos/a.png", "vers": "photos" }),
            400,
            "",
        ),
    ] {
        let mut corps = corps;
        if corps["operations"].is_null() {
            corps["operations"] = json!([]);
        }
        let (s, t) = e.retouches("POST", "enregistrer", corps.clone()).await;
        assert_eq!(s, statut, "{corps} : {t}");
        assert!(t.contains(dit), "{corps} : {t}");
    }
    let r = http()
        .post(format!(
            "http://{}/api/projects/{}/images/apercu",
            e.host, e.project
        ))
        .json(&json!({}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 401);
    let (s, _) = e
        .retouches(
            "POST",
            "../../inconnu/images/apercu",
            json!({ "chemin": "a" }),
        )
        .await;
    assert_eq!(s, 404);
}

// --- Les modèles ----------------------------------------------------------------

#[tokio::test]
async fn an_image_is_created_and_the_card_moves_to_it() {
    let (e, p, mut c) = atelier().await;
    let carte = e.carte_image(json!({})).await;
    let demande = json!({ "modele": "local", "description": " Un phare rouge ", "format": "paysage", "transparent": true, "carte": carte });
    let t = e.image_ok("creer", demande.clone()).await;
    assert_eq!(
        (&t["etat"], &t["quoi"]),
        (&json!("encours"), &json!("creer"))
    );
    assert_eq!(
        (&t["texte"], &t["carte"]),
        (&json!("Un phare rouge"), &json!(carte))
    );
    assert_eq!(t["etape"], "Le modèle dessine…");
    assert!(time_is_rfc3339(t["depuis"].as_str().unwrap()));
    let fin = c.expect("l'image", est_fini).await["travail"].clone();
    assert_eq!(fin["id"], t["id"]);
    assert_eq!(
        (&fin["etat"], &fin["raison"]),
        (&json!("fini"), &json!(null))
    );
    assert_eq!(fin["chemin"], "images/un-phare-rouge.png");
    assert_eq!(e.travaux().await, [fin]);
    assert_eq!(
        lue(&e.image_ecrite("images/un-phare-rouge.png"))
            .get_pixel(9, 9)
            .0,
        ROUGE
    );

    let (route, entetes, corps) = p.recues().remove(0);
    assert_eq!(route, "/v1/images/generations");
    assert!(!entetes.contains_key("authorization"), "pas de clé gardée");
    assert_eq!(
        serde_json::from_slice::<Value>(&corps).unwrap(),
        json!({ "model": "peintre", "prompt": "Un phare rouge", "n": 1, "size": "1536x1024", "background": "transparent", "output_format": "png" })
    );
    e.doc(|doc| {
        let lue = binome_core::cartes::lire(doc, &carte).unwrap();
        assert_eq!(lue.element.text, "un-phare-rouge.png");
        assert!(lue.etat.is_empty(), "{:?}", lue.etat);
        let valeurs = binome_core::modeles::valeurs(doc, &carte);
        assert_eq!(valeurs["chemin"], "images/un-phare-rouge.png");
    });

    // La même demande n'écrase rien, et la carte garde l'image d'avant.
    e.image_ok("creer", demande).await;
    let fin = c.expect("la seconde", est_fini).await["travail"].clone();
    assert_eq!(fin["chemin"], "images/un-phare-rouge-2.png");
    let etat = e.doc(|doc| binome_core::cartes::lire(doc, &carte).unwrap().etat);
    assert_eq!(etat["avant"], "images/un-phare-rouge.png");
    assert_eq!(e.travaux().await[0], fin, "le plus récent d'abord");
}

#[tokio::test]
async fn a_zone_changes_and_nothing_else() {
    let (e, p, mut c) = atelier().await;
    let carte = e.carte_image(json!({ "chemin": "photos/a.png" })).await;
    let pile = json!({ "id": carte, "etat": { "operations": [{ "op": "flou", "force": 3 }] } });
    e.ok("a1", "modifier_carte", pile).await;
    let demande = json!({ "modele": "local", "chemin": "photos/a.png", "description": "Du rouge", "zone": [0.5, 0, 0.5, 1], "carte": carte });
    e.image_ok("modifier", demande).await;
    let fin = c.expect("l'image", est_fini).await["travail"].clone();
    assert_eq!(fin["chemin"], "photos/a-2.png", "{fin}");
    let faite = lue(&e.image_ecrite("photos/a-2.png"));
    assert_eq!(faite.dimensions(), (400, 200));
    assert!((0..200).all(|x| (0..200).all(|y| faite.get_pixel(x, y).0 == BLEU)));
    assert_eq!(faite.get_pixel(300, 100).0, ROUGE);

    let (route, _, corps) = p.recues().remove(0);
    assert_eq!(route, "/v1/images/edits");
    for mot in [
        "name=\"image[]\"",
        "name=\"mask\"",
        "Du rouge",
        "1024x1024",
        "peintre",
    ] {
        assert!(contient(&corps, mot), "{mot}");
    }
    let etat = e.doc(|doc| binome_core::cartes::lire(doc, &carte).unwrap().etat);
    assert_eq!(Value::Object(etat), json!({ "avant": "photos/a.png" }));
    assert_eq!(
        lue(&e.image_ecrite("photos/a.png")).get_pixel(300, 100).0,
        BLEU
    );

    // Sans zone : toute l'image, à la taille du modèle, et pas de masque.
    let demande = json!({ "modele": "LOCAL", "chemin": "photos/a.png", "description": "Du rouge" });
    e.image_ok("modifier", demande).await;
    let fin = c.expect("l'image", est_fini).await["travail"].clone();
    assert_eq!(fin["chemin"], "photos/a-3.png");
    assert_eq!(
        lue(&e.image_ecrite("photos/a-3.png")).dimensions(),
        (256, 256)
    );
    let (_, _, corps) = p.recues().remove(1);
    assert!(!contient(&corps, "name=\"mask\"") && contient(&corps, "1536x1024"));
}

#[tokio::test]
async fn gemini_is_spoken_too() {
    let (e, p, mut c) = atelier().await;
    e.regler_modeles(&[("g", "gemini", &p.adresse())]);
    let cle = json!({ "valeur": CLE });
    let (s, t) = e.modeles_images("PUT", "modeles/g/cle", cle).await;
    assert_eq!(s, 204, "{t}");
    let creer = json!({ "modele": "g", "description": "Un chat", "format": "portrait", "transparent": true });
    e.image_ok("creer", creer).await;
    let fin = c.expect("l'image", est_fini).await["travail"].clone();
    assert_eq!(fin["chemin"], "images/un-chat.png", "{fin}");
    let zone = json!({ "modele": "g", "chemin": "photos/a.png", "description": "Du rouge", "zone": [0, 0, 0.25, 0.5] });
    e.image_ok("modifier", zone).await;
    let fin = c.expect("la zone", est_fini).await["travail"].clone();
    let faite = lue(&e.image_ecrite(fin["chemin"].as_str().unwrap()));
    assert_eq!(faite.get_pixel(2, 2).0, ROUGE);
    assert_eq!(faite.get_pixel(100, 100).0, BLEU);

    let recues = p.recues();
    let corps = |i: usize| serde_json::from_slice::<Value>(&recues[i].2).unwrap();
    assert_eq!(recues[0].0, "/v1/interactions");
    assert_eq!(recues[0].1["x-goog-api-key"], CLE);
    assert_eq!(recues[0].1["api-revision"], "2026-05-20");
    assert_eq!(
        corps(0),
        json!({
            "model": "peintre", "store": false,
            "input": [{ "type": "text", "text": "Un chat" }],
            "response_format": { "type": "image", "mime_type": "image/png", "aspect_ratio": "2:3", "background": "transparent" }
        })
    );
    let v = corps(1);
    let texte = v["input"][0]["text"].as_str().unwrap();
    assert!(
        texte.starts_with("Du rouge\n\n") && texte.contains("0 % à 50 %"),
        "{texte}"
    );
    let envoyee = STANDARD.decode(v["input"][1]["data"].as_str().unwrap());
    assert_eq!(lue(&envoyee.unwrap()).dimensions(), (1024, 1024));

    // Un refus dit en mots.
    let non = json!({ "modele": "g", "description": "interdit", "format": "carre" });
    e.image_ok("creer", non).await;
    let fin = c.expect("le refus", est_fini).await["travail"].clone();
    assert_eq!(
        fin["raison"],
        "« G » n'a pas rendu d'image : Je ne peux pas."
    );
}

#[tokio::test]
async fn a_service_that_fails_says_why_and_never_the_key() {
    let (e, p, mut c) = atelier().await;
    e.modeles_images(
        "PUT",
        "modeles/local/cle",
        json!({ "valeur": format!(" {CLE} ") }),
    )
    .await;
    for (mot, dit) in [
        ("interdit", "« LOCAL » a refusé : Refus pour [secret clé]"),
        ("ailleurs", "« LOCAL » renvoie ailleurs"),
        ("autre site", "sur un autre site"),
        ("rien", "« LOCAL » n'a pas rendu d'image."),
        ("charabia", "n'est pas une image"),
        ("code 401", "« LOCAL » refuse cette clé (erreur 401)"),
        ("code 403", "« LOCAL » refuse cette clé (erreur 403)"),
        ("code 429", "« LOCAL » dit que la limite est atteinte"),
        ("code 500", "« LOCAL » a rencontré une erreur"),
        ("bien trop", "« LOCAL » a rendu une réponse trop lourde."),
    ] {
        let demande = json!({ "modele": "local", "description": mot, "format": "carre" });
        e.image_ok("creer", demande).await;
        let fin = c.expect(mot, est_fini).await["travail"].clone();
        assert_eq!(fin["etat"], "erreur", "{mot}");
        let raison = fin["raison"].as_str().unwrap();
        assert!(raison.contains(dit), "{mot} : {raison}");
        assert!(!raison.contains(CLE));
    }
    assert!(!e.est_la("images"), "rien n'est écrit");
    assert!(
        p.recues()
            .iter()
            .all(|(_, h, _)| h["authorization"] == format!("Bearer {CLE}"))
    );
    // Rangée chez lui : on va l'y chercher.
    let demande = json!({ "modele": "local", "description": "par adresse", "format": "carre", "vers": "x.png" });
    e.image_ok("creer", demande).await;
    c.expect("l'image", est_fini).await;
    assert_eq!(lue(&e.image_ecrite("x.png")).dimensions(), (64, 32));
    // La plus lourde réponse admise est lue.
    let demande = json!({ "modele": "local", "description": "juste assez", "format": "carre", "vers": "y.png" });
    e.image_ok("creer", demande).await;
    let fin = c.expect("la réponse pleine", est_fini).await["travail"].clone();
    assert_eq!(fin["etat"], "fini", "{}", fin["raison"]);
    // Sans clé gardée, il en demande une.
    e.regler_modeles(&[("nu", "openai", &p.adresse())]);
    let demande = json!({ "modele": "nu", "description": "code 401", "format": "carre" });
    e.image_ok("creer", demande).await;
    let fin = c.expect("la clé", est_fini).await["travail"].clone();
    assert_eq!(fin["raison"], "« NU » demande une clé (erreur 401)");
    // Éteint, il ne répond pas.
    e.regler_modeles(&[("local", "openai", "http://127.0.0.1:1/v1")]);
    let demande = json!({ "modele": "local", "description": "x", "format": "carre" });
    e.image_ok("creer", demande).await;
    let fin = c.expect("l'échec", est_fini).await["travail"].clone();
    assert!(
        fin["raison"].as_str().unwrap().contains("ne répond pas"),
        "{fin}"
    );
}

#[tokio::test]
async fn a_key_is_kept_and_never_given_back() {
    let (e, p, _c) = atelier().await;
    e.regler_modeles(&[
        ("local", "openai", &p.adresse()),
        ("loin", "gemini", "https://images.invalid/v1"),
    ]);
    let liste = |t: String| json_de(&t)["modeles"].clone();
    let (_, t) = e.modeles_images("GET", "modeles", json!({})).await;
    assert_eq!(
        liste(t),
        json!([
            { "id": "local", "nom": "LOCAL", "modele": "peintre", "local": true, "cle": false },
            { "id": "loin", "nom": "LOIN", "modele": "peintre", "local": false, "cle": false }
        ])
    );
    for (id, valeur, statut) in [
        ("loin", CLE, 204),
        ("absent", CLE, 404),
        ("local", "abc", 400),
        ("local", "clé accentuée", 400),
    ] {
        let route = format!("modeles/{id}/cle");
        let (s, t) = e
            .modeles_images("PUT", &route, json!({ "valeur": valeur }))
            .await;
        assert_eq!(s, statut, "{id} {valeur} : {t}");
    }
    let (_, t) = e.modeles_images("GET", "modeles", json!({})).await;
    assert!(!t.contains(CLE));
    let l = liste(t);
    assert_eq!((&l[0]["cle"], &l[1]["cle"]), (&json!(false), &json!(true)));
    let (s, _) = e
        .modeles_images("DELETE", "modeles/loin/cle", json!({}))
        .await;
    assert_eq!(s, 204);
    let (_, t) = e.modeles_images("GET", "modeles", json!({})).await;
    assert_eq!(liste(t)[1]["cle"], false);

    // « Essayer » liste sans rien créer, avec la clé donnée ou celle gardée.
    let essai = |sorte: &str, cle: Value| json!({ "modele": { "id": "local", "nom": "N", "sorte": sorte, "adresse": p.adresse(), "modele": "" }, "cle": cle });
    let (s, t) = e
        .modeles_images("POST", "essai", essai("openai", json!(CLE)))
        .await;
    assert_eq!((s, liste(t)), (200, json!(["peintre", "bavard"])));
    e.modeles_images(
        "PUT",
        "modeles/local/cle",
        json!({ "valeur": "sk-gardee-12345" }),
    )
    .await;
    let (_, t) = e
        .modeles_images("POST", "essai", essai("gemini", json!(null)))
        .await;
    assert_eq!(liste(t), json!(["nano-banana", "bavard"]));
    let recues = p.recues();
    assert_eq!(recues[0].1["authorization"], format!("Bearer {CLE}"));
    assert_eq!(recues[1].1["x-goog-api-key"], "sk-gardee-12345");
    assert_eq!(p.routes(), ["/v1/models", "/v1/models?pageSize=1000"]);
    let mut faux = essai("openai", json!(null));
    faux["modele"]["adresse"] = json!("http://exemple.fr/v1");
    let (s, t) = e.modeles_images("POST", "essai", faux.clone()).await;
    assert!(s == 400 && t.contains("https://"), "{t}");
    faux["modele"]["adresse"] = json!(format!("http://127.0.0.1:{}/v2", p.port));
    let (s, t) = e.modeles_images("POST", "essai", faux).await;
    assert_eq!(
        (s, t.as_str()),
        (
            502,
            "« N » ne connaît pas ce modèle, ou cette adresse : page introuvable"
        )
    );
}

#[tokio::test]
async fn a_closed_keyring_only_stops_what_needs_a_key() {
    let (e, p, mut c) = atelier().await;
    e.regler_modeles(&[
        ("local", "openai", &p.adresse()),
        ("loin", "openai", "https://images.invalid/v1"),
    ]);
    e.state.set_vault(Arc::new(super::coffre::Ferme));
    let demande =
        |modele: &str| json!({ "modele": modele, "description": "Un phare", "format": "carre" });
    let (s, t) = e.retouches("POST", "creer", demande("loin")).await;
    assert_eq!((s, t.as_str()), (503, "trousseau fermé"));
    e.image_ok("creer", demande("local")).await;
    let fin = c.expect("l'image", est_fini).await["travail"].clone();
    assert_eq!(fin["etat"], "fini", "{fin}");
}

#[tokio::test]
async fn a_bad_request_is_refused_before_anything_leaves() {
    let (e, p, _c) = atelier().await;
    let note = second_word(
        &e.ok("a1", "creer_carte", json!({ "titre": "t", "html": "x" }))
            .await,
    );
    let creer = |plus: Value| {
        let mut v = json!({ "modele": "local", "description": "x", "format": "carre" });
        v.as_object_mut()
            .unwrap()
            .extend(plus.as_object().unwrap().clone());
        v
    };
    for (route, corps, statut, dit) in [
        ("creer", creer(json!({ "description": " " })), 400, "Décris"),
        (
            "creer",
            creer(json!({ "modele": "z" })),
            404,
            "Il y a : LOCAL.",
        ),
        (
            "creer",
            creer(json!({ "carte": "absente" })),
            404,
            "Carte introuvable",
        ),
        (
            "creer",
            creer(json!({ "carte": note })),
            400,
            "pas une carte Image",
        ),
        (
            "creer",
            creer(json!({ "vers": "photos/a.png" })),
            409,
            "existe déjà",
        ),
        ("creer", creer(json!({ "vers": "a.bmp" })), 400, ""),
        ("creer", creer(json!({ "format": "rond" })), 422, ""),
        (
            "modifier",
            creer(json!({ "chemin": "non.png" })),
            404,
            "introuvable",
        ),
        (
            "modifier",
            creer(json!({ "chemin": "photos/a.png", "zone": [0, 0] })),
            400,
            "zone",
        ),
        // Par la page, un modèle ne remplace jamais l'image.
        (
            "modifier",
            creer(json!({ "chemin": "photos/a.png", "vers": "photos/a.png" })),
            409,
            "existe déjà",
        ),
    ] {
        let (s, t) = e.retouches("POST", route, corps.clone()).await;
        assert_eq!(s, statut, "{corps} : {t}");
        assert!(t.contains(dit), "{corps} : {t}");
    }
    e.regler_modeles(&[]);
    let (s, t) = e.retouches("POST", "creer", creer(json!({}))).await;
    assert_eq!(s, 404);
    assert!(t.contains("Aucun modèle d'images n'est réglé"), "{t}");
    assert!(p.routes().is_empty() && e.travaux().await.is_empty());
}

#[tokio::test]
async fn a_stopped_job_writes_nothing() {
    let (e, p, mut c) = atelier().await;
    let lent = json!({ "modele": "local", "description": "lentement", "format": "carre" });
    let t = e.image_ok("creer", lent.clone()).await;
    let route = format!("travaux/{}", t["id"].as_str().unwrap());
    // Si la demande ne part jamais, le test échoue au lieu d'attendre.
    let partie = async {
        while p.routes().is_empty() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(10), partie)
        .await
        .expect("la demande n'est pas partie");
    assert_eq!(e.retouches("DELETE", &route, json!({})).await.0, 204);
    let fin = c.expect("l'arrêt", est_fini).await["travail"].clone();
    assert_eq!(
        (&fin["etat"], &fin["raison"]),
        (&json!("erreur"), &json!("Arrêté."))
    );
    assert!(e.travaux().await.is_empty());
    assert_eq!(
        e.retouches("DELETE", &route, json!({})).await.0,
        204,
        "deux fois"
    );

    // Quatre à la fois ; l'arrêt d'urgence les arrête tous.
    for _ in 0..4 {
        e.image_ok("creer", lent.clone()).await;
    }
    let (s, dit) = e.retouches("POST", "creer", lent).await;
    assert!(s == 409 && dit.starts_with("4 images sont déjà"), "{dit}");
    e.state.emergency_stop(Some(&e.project)).await;
    for _ in 0..4 {
        let fin = c.expect("l'arrêt d'urgence", est_fini).await["travail"].clone();
        assert_eq!(fin["raison"], "Arrêt d'urgence.");
    }
    tokio::time::sleep(Duration::from_millis(800)).await;
    assert!(!e.est_la("images"));
}

#[tokio::test]
async fn the_last_twenty_jobs_are_kept() {
    let (e, _, mut c) = atelier().await;
    let demande = |n: usize| json!({ "modele": "local", "description": format!("rien {n}"), "format": "carre" });
    for n in 0..21 {
        e.image_ok("creer", demande(n)).await;
        c.expect("la fin", est_fini).await;
    }
    let l = e.travaux().await;
    assert_eq!(l.len(), 20);
    assert_eq!(
        (&l[0]["texte"], &l[19]["texte"]),
        (&json!("rien 20"), &json!("rien 1"))
    );
}

// --- Les scripts ------------------------------------------------------------------

#[tokio::test]
async fn a_script_waits_for_room_on_the_machine() {
    let e = env_container(two_agents(), ContainerPref::Auto, &["podman"]).await;
    let regler = async |coeurs: Value| {
        let mut reglages = serde_json::to_value(e.state.store().settings().unwrap()).unwrap();
        reglages["machineCores"] = coeurs;
        let r = http()
            .put(format!("http://{}/api/settings", e.host))
            .header("x-binome-token", TOKEN)
            .json(&reglages)
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 200);
    };
    regler(json!(1)).await;
    e.ecrire_fichier("a.png", png(8, 8, BLEU));
    let mut c = e.join("Maître").await;
    c.say("lent").await;
    c.expect("il travaille", is_message("Assistant", "streaming"))
        .await;
    // Un agent au travail compte 0,5 cœur, un script 1, comme une recette.
    let script =
        json!({ "chemin": "a.png", "langage": "sh", "script": "cp \"$ENTREE\" \"$SORTIE\"" });
    e.image_ok("script", script).await;
    let attente = "En attente d'une place : « serveur » n'a plus que 0,5 cœurs libres";
    c.expect("il attend", |v| {
        v["type"] == "imageTravail"
            && v["travail"]["etape"]
                .as_str()
                .is_some_and(|t| t.starts_with(attente))
    })
    .await;
    assert!(!e.est_la("a-2.png"));
    regler(json!("none")).await;
    let fin = c
        .expect("la fin", |v| {
            v["type"] == "imageTravail" && v["travail"]["etat"] != "encours"
        })
        .await;
    assert_eq!(fin["travail"]["chemin"], "a-2.png", "{fin}");
}

#[tokio::test]
async fn a_script_runs_in_a_container_that_only_sees_the_image() {
    let e = env_container(two_agents(), ContainerPref::Auto, &["podman"]).await;
    let mut c = e.join("Maître").await;
    e.ecrire_fichier("photos/a.jpg", {
        let image = RgbaImage::from_pixel(40, 20, BLEU.into());
        binome_images::ecrire(&image, None, Format::Jpeg(90)).unwrap()
    });
    let script =
        |texte: &str| json!({ "chemin": "photos/a.jpg", "langage": "sh", "script": texte });
    e.image_ok("script", script("cp \"$ENTREE\" \"$SORTIE\""))
        .await;
    let mut etapes = Vec::new();
    let fin = loop {
        let v = c.expect("une étape", |v| v["type"] == "imageTravail").await;
        let t = v["travail"].clone();
        if t["etat"] != "encours" {
            break t;
        }
        etapes.push(t["etape"].as_str().unwrap().to_string());
    };
    assert_eq!(fin["chemin"], "photos/a-2.png", "{fin}");
    assert_eq!(
        lue(&e.image_ecrite("photos/a-2.png")).dimensions(),
        (40, 20)
    );
    assert!(
        etapes
            .iter()
            .any(|x| x.starts_with("Préparation des outils")),
        "{etapes:?}"
    );
    assert_eq!(etapes.last().unwrap(), "Le script tourne…");
    let runs = e.engine_calls_starting("podman run");
    assert_eq!(runs.len(), 1);
    let run = &runs[0];
    assert!(
        run.contains(" --network none ") && run.contains(" --read-only "),
        "{run}"
    );
    assert!(
        run.matches(" -v ").count() == 1 && run.contains(":/image:ro "),
        "{run}"
    );
    assert!(
        run.contains(" --cpus ") && run.contains(&format!("={} ", e.project)),
        "{run}"
    );
    assert!(
        run.contains(" --memory ") && !run.contains("espace-agents"),
        "{run}"
    );

    for (texte, dit) in [
        (
            "echo 'convert: option inconnue' >&2; exit 1",
            "convert: option inconnue",
        ),
        ("exit 3", "Le script s'est arrêté sur une erreur (code 3)."),
        (": > \"$SORTIE\"", "Le script n'a rien écrit dans $SORTIE."),
        ("echo texte > \"$SORTIE\"", "n'est pas une image"),
    ] {
        e.image_ok("script", script(texte)).await;
        let fin = c.expect(texte, est_fini).await["travail"].clone();
        assert!(
            fin["raison"].as_str().unwrap().contains(dit),
            "{texte} : {fin}"
        );
    }
    let (s, t) = e.retouches("POST", "script", script(" ")).await;
    assert_eq!((s, t.as_str()), (400, "Le script est vide."));

    // Arrêté : son conteneur est retiré.
    std::fs::write(e.bin.path().join("script-lent"), "").unwrap();
    let t = e.image_ok("script", script("true")).await;
    let pid = e.bin.path().join("script.pid");
    while !pid.exists() {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let route = format!("travaux/{}", t["id"].as_str().unwrap());
    assert_eq!(e.retouches("DELETE", &route, json!({})).await.0, 204);
    let rm = e.wait_for_call("le retrait", "podman rm").await;
    let run = e.engine_calls_starting("podman run").pop().unwrap();
    let nom = run
        .split(" --name ")
        .nth(1)
        .unwrap()
        .split(' ')
        .next()
        .unwrap();
    assert!(rm.ends_with(nom), "{rm}");
}

#[tokio::test]
async fn without_containers_a_script_never_runs() {
    let (e, ..) = atelier().await;
    let corps = json!({ "chemin": "photos/a.png", "langage": "python", "script": "x" });
    let (s, t) = e.retouches("POST", "script", corps).await;
    assert_eq!(s, 409);
    assert!(
        t.starts_with("Un script ne tourne que dans un conteneur"),
        "{t}"
    );
    // Un long script tient dans la demande : la limite est d'un Mio.
    let long = json!({ "chemin": "photos/a.png", "langage": "python", "script": "x".repeat(5000) });
    let (s, t) = e.retouches("POST", "script", long).await;
    assert_eq!(s, 409, "{t}");
}

// --- Les agents ---------------------------------------------------------------------

#[tokio::test]
async fn an_agent_retouches_with_exact_tools() {
    let (e, _, _c) = atelier().await;
    let carte = e.carte_image(json!({ "chemin": "photos/a.png" })).await;
    let args = json!({ "chemin": "photos/a.png", "operations": [{ "op": "recadrer", "zone": [0, 0, 0.5, 1] }], "carte": carte });
    let (texte, vue) = e.outil_image("a1", "retoucher_image", args.clone()).await;
    assert_eq!(texte, "« photos/a-2.png » est écrite : 200 × 200 pixels.");
    assert_eq!(vue.dimensions(), (200, 200));
    let etat = e.doc(|doc| binome_core::cartes::lire(doc, &carte).unwrap().etat);
    assert_eq!(etat["avant"], "photos/a.png");
    assert_eq!(e.journal_tail().actor_id, "a1");

    // Lui seul peut remplacer l'image, en la nommant.
    let dessus = json!({ "chemin": "photos/a.png", "operations": [{ "op": "redimensionner", "largeur": 2000 }], "vers": "./photos/a.png" });
    let (texte, vue) = e.outil_image("a1", "retoucher_image", dessus).await;
    assert_eq!(
        texte,
        "« photos/a.png » est écrite : 2000 × 1000 pixels. Elle est réduite ici."
    );
    assert_eq!(vue.dimensions(), (1024, 512));
    let juste = json!({ "chemin": "photos/a.png", "operations": [{ "op": "redimensionner", "largeur": 1024 }], "vers": "juste.png" });
    let (texte, _) = e.outil_image("a1", "retoucher_image", juste).await;
    assert_eq!(texte, "« juste.png » est écrite : 1024 × 512 pixels.");

    for (args, dit) in [
        (
            json!({ "chemin": "photos/a.png" }),
            "« operations » ou « script »",
        ),
        (
            json!({ "chemin": "photos/a.png", "operations": [], "script": "x" }),
            "« operations » ou « script »",
        ),
        (
            json!({ "chemin": "photos/a.png", "script": "x" }),
            "Un script ne tourne que",
        ),
        (
            json!({ "chemin": "photos/a.png", "script": "x", "langage": "perl" }),
            "sh ou python",
        ),
        (
            json!({ "chemin": "photos/a.png", "operations": [], "vers": "photos/a-2.png" }),
            "existe déjà",
        ),
        (
            json!({ "chemin": "photos/a.png", "operations": [], "carte": "non" }),
            "Carte introuvable",
        ),
        (
            json!({ "chemin": "absent.png", "operations": [] }),
            "Fichier introuvable",
        ),
        (json!({ "chemin": ".git/a.png", "operations": [] }), ".git"),
        (
            json!({ "chemin": "photos", "operations": [] }),
            "n'est pas un fichier",
        ),
        (json!({ "operations": [] }), "« chemin »"),
    ] {
        let t = e.fails("a1", "retoucher_image", args.clone()).await;
        assert!(t.contains(dit), "{args} : {t}");
    }
}

#[tokio::test]
async fn an_image_is_read_up_to_fifty_mebibytes() {
    let (e, _, _c) = atelier().await;
    const MAX: u64 = 50 * 1024 * 1024;
    // Au-delà de 5 Mio, le fichier se lit du disque, et non d'un seul bloc.
    for (nom, taille, statut, dit) in [
        ("moyen.png", 6 * 1024 * 1024, 400, "n'est pas une image"),
        ("plein.png", MAX, 400, "n'est pas une image"),
        ("trop.png", MAX + 1, 413, "50 Mio au plus"),
    ] {
        e.ecrire_fichier(nom, "");
        let f = std::fs::File::options()
            .write(true)
            .open(e.travail().join(nom))
            .unwrap();
        f.set_len(taille).unwrap();
        let corps = json!({ "chemin": nom, "operations": [] });
        let (s, t) = e.retouches("POST", "enregistrer", corps).await;
        assert_eq!(s, statut, "{nom} : {t}");
        assert!(t.contains(dit), "{nom} : {t}");
    }
}

#[tokio::test]
async fn an_agent_stays_in_its_folders_and_its_copy() {
    let docs = tempfile::tempdir().unwrap();
    std::fs::write(docs.path().join("a.png"), png(8, 8, BLEU)).unwrap();
    let e = env(two_agents()).await;
    let mut agents = two_agents();
    agents[1]["workspace"] = json!("copy");
    let r = e
        .put_project(
            json!({ "agents": agents, "extraFolders": [{ "path": docs.path(), "name": "Docs" }] }),
        )
        .await;
    assert!(r.status().is_success());
    let lire = "/dossiers/Docs/a.png";
    let refus = e
        .fails(
            "a1",
            "retoucher_image",
            json!({ "chemin": lire, "operations": [] }),
        )
        .await;
    assert_eq!(
        refus,
        "« /dossiers/Docs/a-2.png » est dans un dossier en lecture seule."
    );
    let ailleurs = json!({ "chemin": lire, "operations": [], "vers": "a.png" });
    e.outil_image("a1", "retoucher_image", ailleurs).await;
    assert!(e.est_la("a.png"));
    // Un lien vers le dehors ne se suit pas.
    std::os::unix::fs::symlink(docs.path().join("a.png"), e.travail().join("lien.png")).unwrap();
    let t = e
        .fails(
            "a1",
            "retoucher_image",
            json!({ "chemin": "lien.png", "operations": [] }),
        )
        .await;
    assert_eq!(t, "« lien.png » n'est pas un fichier.");
    // En copie, une carte du projet ne verrait pas l'image.
    let carte = e.carte_image(json!({ "chemin": "a.png" })).await;
    let t = e
        .fails(
            "a2",
            "retoucher_image",
            json!({ "chemin": "a.png", "operations": [], "carte": carte }),
        )
        .await;
    assert!(t.contains("dans ta copie"), "{t}");
}

#[tokio::test]
async fn an_agent_in_its_copy_retouches_there_and_not_in_the_project() {
    let docs = tempfile::tempdir().unwrap();
    std::fs::write(docs.path().join("d.png"), png(8, 8, BLEU)).unwrap();
    let mut agents = two_agents();
    agents[0]["workspace"] = json!("copy");
    let e = env(agents.clone()).await;
    let r = e
        .put_project(
            json!({ "agents": agents, "extraFolders": [{ "path": docs.path(), "name": "Docs", "write": true }] }),
        )
        .await;
    assert!(r.status().is_success());
    e.ecrire_fichier("a.png", png(40, 20, BLEU));
    let copie = e.data.path().join(&e.project).join("copies/a1/travail");
    let tourner = json!([{ "op": "tourner", "degres": 90 }]);
    let vers = |de: &str, vers: &str| json!({ "chemin": de, "operations": tourner, "vers": vers });

    // Sa copie n'est pas encore faite : rien ne se lit ni ne s'écrit ailleurs.
    let t = e
        .fails("a1", "retoucher_image", vers("a.png", "neuve.png"))
        .await;
    assert_eq!(t, "Ta copie de travail n'est pas prête.");
    assert!(!copie.exists());

    let mut c = e.join("Maître").await;
    c.say("code:ecrit b.txt b\\n").await;
    e.tour_fini(&mut c, "Assistant", "done").await;
    // Le projet avance de son côté : c'est l'image de la copie qui se lit.
    e.ecrire_fichier("a.png", png(10, 10, BLEU));
    let (texte, _) = e
        .outil_image("a1", "retoucher_image", vers("a.png", "neuve.png"))
        .await;
    assert_eq!(texte, "« neuve.png » est écrite : 20 × 40 pixels.");
    assert!(copie.join("neuve.png").is_file());
    assert!(!e.est_la("neuve.png"));
    // Comme pour ses autres outils, le reste se lit sans s'écrire.
    let (_, vue) = e
        .outil_image(
            "a1",
            "retoucher_image",
            vers("/dossiers/Docs/d.png", "d.png"),
        )
        .await;
    assert_eq!(vue.dimensions(), (8, 8));
    let t = e
        .fails(
            "a1",
            "retoucher_image",
            vers("a.png", "/dossiers/Docs/e.png"),
        )
        .await;
    assert_eq!(
        t,
        "« /dossiers/Docs/e.png » est dans un dossier en lecture seule."
    );
    assert!(!docs.path().join("e.png").exists());
}

#[tokio::test]
async fn an_agent_in_a_thread_retouches_in_the_folder_of_the_thread() {
    let (e, p, mut c) = atelier().await;
    let un = fil(&mut c, "Un", &["a1"]).await;
    c.say_in(&un, "un mot").await;
    c.expect("réponse", is_done_in("Assistant", un.clone()))
        .await;
    // L'image du fil n'est plus celle du projet.
    std::fs::write(e.dossier_fil(&un).join("a.png"), png(40, 20, BLEU)).unwrap();
    let la = format!("a1&fil={un}");
    let mut args = json!({
        "chemin": "a.png", "vers": "neuve.png",
        "operations": [{ "op": "tourner", "degres": 90 }]
    });
    let (texte, _) = e.outil_image(&la, "retoucher_image", args.clone()).await;
    assert_eq!(texte, "« neuve.png » est écrite : 20 × 40 pixels.");
    assert!(e.dossier_fil(&un).join("neuve.png").is_file());
    assert!(!e.est_la("neuve.png"));
    // Une carte montre le projet, pas ce dossier.
    args["carte"] = json!(e.carte_image(json!({})).await);
    let t = e.fails(&la, "retoucher_image", args).await;
    assert!(t.contains("Ce fil a son propre dossier"), "{t}");
    // Un travail long s'y écrit aussi ; le même agent, ailleurs, ne le suit pas.
    let creer = json!({ "description": "un phare", "chemin": "phare.png" });
    e.outil_image(&la, "creer_image", creer).await;
    assert!(e.dossier_fil(&un).join("phare.png").is_file());
    let id = e.travaux().await[0]["id"].clone();
    let suivre = json!({ "travail": id });
    e.outil_image(&la, "suivre_image", suivre.clone()).await;
    let t = e.fails("a1", "suivre_image", suivre).await;
    assert!(t.contains("à toi"), "{t}");
    drop(p);
}

#[tokio::test]
async fn an_agent_never_has_drawn_what_it_could_not_write() {
    let docs = tempfile::tempdir().unwrap();
    let (e, p, _c) = atelier().await;
    let mut agents = two_agents();
    agents[0]["folders"] = json!([]);
    let r = e
        .put_project(
            json!({ "agents": agents, "extraFolders": [{ "path": docs.path(), "name": "Docs", "write": true }] }),
        )
        .await;
    assert!(r.status().is_success());
    // Ce dossier est au projet, pas à lui : le modèle n'est pas dérangé.
    let args = json!({ "description": "Un phare", "chemin": "/dossiers/Docs/a.png" });
    e.fails("a1", "creer_image", args).await;
    assert!(p.routes().is_empty(), "{:?}", p.routes());
}

#[tokio::test]
async fn an_agent_uses_a_local_model_without_asking() {
    let (e, p, _c) = atelier().await;
    let (texte, vue) = e
        .outil_image("a1", "creer_image", json!({ "description": "Un phare" }))
        .await;
    assert_eq!(
        texte,
        "« images/un-phare.png » est écrite : 256 × 256 pixels."
    );
    assert_eq!(vue.get_pixel(5, 5).0, ROUGE);
    let args = json!({ "chemin": "photos/a.png", "description": "Rouge", "zone": [0, 0, 0.1, 0.1], "vers": "photos/a.png" });
    e.outil_image("a1", "retoucher_par_modele", args).await;
    let faite = lue(&e.image_ecrite("photos/a.png"));
    assert_eq!(
        (faite.get_pixel(1, 1).0, faite.get_pixel(399, 199).0),
        (ROUGE, BLEU)
    );
    assert_eq!(p.routes(), ["/v1/images/generations", "/v1/images/edits"]);

    for (outil, args, dit) in [
        (
            "creer_image",
            json!({ "description": "x", "format": "rond" }),
            "carre, paysage ou portrait",
        ),
        (
            "creer_image",
            json!({ "description": "x", "transparent": "oui" }),
            "true ou false",
        ),
        (
            "creer_image",
            json!({ "description": "x", "chemin": "photos/a.png" }),
            "existe déjà",
        ),
        (
            "creer_image",
            json!({ "description": "x", "modele": "z" }),
            "Pas de modèle d'images « z »",
        ),
        (
            "creer_image",
            json!({ "description": "interdit" }),
            "« LOCAL » a refusé",
        ),
        (
            "retoucher_par_modele",
            json!({ "description": "x", "chemin": "b.png" }),
            "introuvable",
        ),
        (
            "retoucher_par_modele",
            json!({ "description": "x", "chemin": "photos/a.png", "zone": "z" }),
            "zone",
        ),
        (
            "suivre_image",
            json!({ "travail": "inconnu" }),
            "Pas de travail « inconnu »",
        ),
        ("suivre_image", json!({}), "« travail »"),
    ] {
        let t = e.fails("a1", outil, args.clone()).await;
        assert!(t.contains(dit), "{args} : {t}");
    }
    // Un travail fini se rend encore, à celui qui l'a demandé.
    let id = e.travaux().await[1]["id"].clone();
    let (texte, _) = e
        .outil_image("a1", "suivre_image", json!({ "travail": id }))
        .await;
    assert!(texte.starts_with("« photos/a.png » est écrite"), "{texte}");
    let t = e
        .fails("a2", "suivre_image", json!({ "travail": id }))
        .await;
    assert!(t.contains("à toi"), "{t}");
}

#[tokio::test]
async fn the_human_can_stop_the_image_of_an_agent() {
    let (e, _, _c) = atelier().await;
    let arret = async {
        let attente = async {
            loop {
                if let Some(t) = e.travaux().await.first() {
                    break t["id"].as_str().unwrap().to_string();
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        };
        let id = tokio::time::timeout(Duration::from_secs(10), attente)
            .await
            .expect("un travail");
        e.retouches("DELETE", &format!("travaux/{id}"), json!({}))
            .await
    };
    let args = json!({ "description": "lentement" });
    let (t, _) = tokio::join!(e.fails("a1", "creer_image", args), arret);
    assert_eq!(t, "L'humain a arrêté ce travail.");
}

#[tokio::test]
async fn a_distant_service_waits_for_the_human() {
    let (e, _, mut c) = atelier().await;
    e.regler_modeles(&[("loin", "openai", "https://images.invalid/v1")]);
    let demande = |v: &Value| v["type"] == "permission";
    let repondre = |p: &Value, choix: Value| json!({ "type": "permit", "requestId": p["requestId"], "optionId": choix });
    let refuser = async {
        let p = c.expect("la demande", demande).await;
        c.send(repondre(&p, json!("refuser"))).await;
        p
    };
    let args =
        json!({ "chemin": "photos/a.png", "description": "Du rouge", "zone": [0, 0, 0.1, 0.1] });
    let (t, p) = tokio::join!(e.fails("a1", "retoucher_par_modele", args), refuser);
    assert_eq!(
        t,
        "L'humain a refusé : Faire redessiner « photos/a.png » par « LOIN »."
    );
    assert_eq!((&p["kind"], &p["agentId"]), (&json!("image"), &json!("a1")));
    assert_eq!(
        p["detail"],
        "Service : LOIN (https://images.invalid/v1)\nModèle : peintre\nImage envoyée : « photos/a.png », un carré autour de la zone à changer (tout, si elle est trop grande)\nConsigne : Du rouge"
    );
    assert!(e.travaux().await.is_empty());

    // Accordé : la demande part (ici, vers personne).
    let accorder = async {
        let p = c.expect("la demande", demande).await;
        c.send(repondre(&p, json!("autoriser"))).await;
        p
    };
    let args = json!({ "description": "Un phare" });
    let (t, p) = tokio::join!(e.fails("a1", "creer_image", args), accorder);
    assert!(t.starts_with("« LOIN »"), "{t}");
    assert_eq!(p["title"], "Créer une image avec « LOIN »");
    assert!(!p["detail"].as_str().unwrap().contains("Image envoyée"));
    assert_eq!(e.travaux().await.len(), 1);

    // Ce qui ne peut pas marcher ne dérange personne.
    let t = e
        .fails(
            "a1",
            "retoucher_par_modele",
            json!({ "chemin": "non.png", "description": "x" }),
        )
        .await;
    assert!(t.contains("introuvable"), "{t}");
    app_approval(&e, "image", "auto");
    let t = e
        .fails("a1", "creer_image", json!({ "description": "Un phare" }))
        .await;
    assert!(t.starts_with("« LOIN »"), "{t}");
}
