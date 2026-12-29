//! Les flux de travail (docs/flux.md) : les étapes, les branches, les
//! boucles, l'arrêt, l'humain, les déclencheurs, les crochets et les outils.

use super::*;

#[path = "flux/departs.rs"]
mod departs;

#[path = "flux/appels.rs"]
mod appels;

#[path = "flux/versions.rs"]
mod versions;

#[path = "flux/rejouer.rs"]
mod rejouer;

#[path = "flux/bibliotheque.rs"]
mod bibliotheque;

#[path = "flux/livres.rs"]
mod livres;

#[path = "flux/services.rs"]
mod services;

#[path = "flux/apprentissage.rs"]
mod apprentissage;

#[path = "flux/recherche.rs"]
mod recherche;

use binome_core::protocol::ApprovalKind;
use binome_core::{Actor, ops};
use binome_flux::{Flux, doc};

fn humain() -> Actor {
    Actor {
        id: "h".into(),
        name: "Maître".into(),
        kind: binome_core::ActorKind::Human,
    }
}

/// Une étape : nom, sorte, réglages.
pub(crate) fn etape(nom: &str, sorte: &str, params: Value) -> Value {
    json!({ "nom": nom, "sorte": sorte, "params": params })
}

/// Un flux dont les étapes se suivent ; `liens` en ajoute, `de.sortie vers`.
pub(crate) fn suite(nom: &str, depart: Value, etapes: Vec<Value>) -> Value {
    let mut noeuds = vec![etape("Départ", "depart", depart)];
    noeuds.extend(etapes);
    let liens: Vec<Value> = noeuds
        .windows(2)
        .map(|p| json!({ "de": p[0]["nom"], "vers": p[1]["nom"] }))
        .collect();
    json!({ "nom": nom, "noeuds": noeuds, "liens": liens })
}

fn relier(flux: &mut Value, liens: &[(&str, &str, &str)]) {
    flux["liens"] = liens
        .iter()
        .map(|(de, sortie, vers)| json!({ "de": de, "sortie": sortie, "vers": vers }))
        .collect();
}

fn python(nom: &str, code: &str) -> Value {
    etape(nom, "script", json!({ "langage": "python", "code": code }))
}

pub(crate) fn resultat(valeur: &str) -> Value {
    etape("Résultat", "resultat", json!({ "valeur": valeur }))
}

/// Un flux lancé juste après une retouche : la demande arrive la première, et
/// le moteur attend la retouche. Une lecture, elle, n'attend pas.
#[tokio::test]
async fn a_flow_starts_with_what_its_page_already_wrote() {
    use binome_core::loro::{ExportMode, LoroDoc};
    let e = env(two_agents()).await;
    let id = e.flux(suite("Dit", json!({}), vec![resultat("avant")]));
    let mut c = Client::join(&e.host, &e.project, "h").await;
    let copie = LoroDoc::new();
    copie.import(&e.salle().snapshot().unwrap()).unwrap();
    let avant = copie.oplog_vv();
    let neuf = Flux::lire(&suite("Dit", json!({}), vec![resultat("après")])).unwrap();
    doc::remplacer(&copie, &id, &neuf).unwrap();
    copie.commit();
    let update = copie.export(ExportMode::updates(&avant)).unwrap();
    let pair = copie.peer_id();
    let n = *copie.oplog_vv().get(&pair).unwrap();

    let demande = |methode: &str, reste: String, ecrits: String| {
        let url = format!("http://{}/api/projects/{}/{reste}", e.host, e.project);
        http()
            .request(methode.parse().unwrap(), url)
            .header("x-binome-token", TOKEN)
            .header("x-binome-ecrits", ecrits)
            .json(&json!({}))
            .send()
    };
    let ecrits = format!("ailleurs 1 5, {} {pair} {n}", e.project);
    let debut = std::time::Instant::now();
    let lue = demande("GET", "flux/executions".into(), ecrits.clone());
    assert_eq!(lue.await.unwrap().status(), 200);
    assert!(
        debut.elapsed() < Duration::from_secs(2),
        "une lecture n'attend pas"
    );

    let lancer = format!("flux/{id}/lancer");
    let retouche = async {
        tokio::time::sleep(Duration::from_millis(400)).await;
        let trame = binome_core::protocol::Frame::Update(update).encode().into();
        c.ws.send(Message::Binary(trame)).await.unwrap();
    };
    let debut = std::time::Instant::now();
    let (r, ()) = tokio::join!(demande("POST", lancer.clone(), ecrits), retouche);
    let duree = debut.elapsed();
    assert!(
        duree < Duration::from_secs(2),
        "dès que la retouche est là : {duree:?}"
    );
    let corps: Value = r.unwrap().json().await.unwrap();
    let run = corps["execution"].as_str().unwrap();
    let recit = e.fini(run).await;
    assert_eq!(recit["sortie"], "après", "{recit}");

    // Une écriture qui n'arrive jamais ne bloque pas pour toujours.
    let perdue = format!("{} {pair} {}", e.project, n + 100);
    let debut = std::time::Instant::now();
    let r = demande("POST", lancer, perdue).await.unwrap();
    assert_eq!(r.status(), 200);
    let duree = debut.elapsed();
    assert!(duree > Duration::from_secs(2), "{duree:?}");
    assert!(duree < Duration::from_secs(15), "{duree:?}");
}

impl Env {
    /// Range un flux dans le projet, comme l'éditeur ; rend son id.
    pub(crate) fn flux(&self, v: Value) -> String {
        let flux = Flux::lire(&v).unwrap();
        self.salle()
            .edit(&humain(), "flux", |d| doc::creer(d, &flux))
            .unwrap()
    }

    fn salle(&self) -> std::sync::Arc<binome_server::Room> {
        self.state.room(&self.project).unwrap()
    }

    pub(crate) async fn flux_api(&self, methode: &str, reste: &str, corps: Value) -> (u16, Value) {
        let url = format!("http://{}/api/projects/{}/{reste}", self.host, self.project);
        let r = http()
            .request(methode.parse().unwrap(), url)
            .header("x-binome-token", TOKEN)
            .json(&corps)
            .send()
            .await
            .unwrap();
        let statut = r.status().as_u16();
        let texte = r.text().await.unwrap();
        (statut, serde_json::from_str(&texte).unwrap_or(json!(texte)))
    }

    async fn lancer(&self, flux: &str, entree: Value) -> String {
        let (statut, r) = self
            .flux_api(
                "POST",
                &format!("flux/{flux}/lancer"),
                json!({ "entree": entree }),
            )
            .await;
        assert_eq!(statut, 200, "{r}");
        r["execution"].as_str().unwrap().to_string()
    }

    async fn recit(&self, id: &str) -> Value {
        self.flux_api("GET", &format!("flux/executions/{id}"), Value::Null)
            .await
            .1
    }

    async fn recit_ou(&self, id: &str, quoi: &str, ok: impl Fn(&Value) -> bool) -> Value {
        for _ in 0..400 {
            let r = self.recit(id).await;
            if ok(&r) {
                return r;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!("{quoi} : {}", self.recit(id).await);
    }

    async fn fini(&self, id: &str) -> Value {
        self.recit_ou(id, "fin", |r| {
            !["attente", "en-cours"].contains(&r["etat"].as_str().unwrap_or("en-cours"))
        })
        .await
    }

    /// Lance et attend la fin.
    pub(crate) async fn mener(&self, v: Value, entree: Value) -> Value {
        let id = self.flux(v);
        let e = self.lancer(&id, entree).await;
        self.fini(&e).await
    }

    async fn repondre(&self, id: &str, etape: &str, valeur: Value) -> (u16, Value) {
        let corps = json!({ "etape": etape, "valeur": valeur });
        self.flux_api("POST", &format!("flux/executions/{id}/repondre"), corps)
            .await
    }

    /// Attend que ce flux ait `n` exécutions finies ; la plus récente d'abord.
    async fn executions(&self, flux: &str, n: usize) -> Vec<Value> {
        for _ in 0..400 {
            let l = self
                .flux_api("GET", &format!("flux/executions?flux={flux}"), Value::Null)
                .await
                .1;
            let l = l.as_array().unwrap().clone();
            if l.iter().filter(|e| e.get("duree").is_some()).count() >= n {
                return l;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!("{n} exécutions attendues de {flux}");
    }

    fn sans_validation(&self) {
        let store = self.state.store();
        let mut s = store.settings().unwrap();
        s.approvals.insert(
            ApprovalKind::Flow,
            binome_store::heritage::ApprovalMode::Auto,
        );
        store.save_settings(&s).unwrap();
    }
}

/// Le dernier passage de l'étape de ce nom.
fn passage(r: &Value, nom: &str) -> Value {
    let noeuds = r["definition"]["noeuds"].as_array().unwrap();
    let id = noeuds.iter().find(|n| n["nom"] == nom).unwrap()["id"]
        .as_str()
        .unwrap();
    let mut p = r["etapes"][id]["passages"]
        .as_array()
        .and_then(|p| p.last().cloned())
        .unwrap_or_default();
    p["etat"] = r["etapes"][id]["etat"].clone();
    p["fois"] = r["etapes"][id]["fois"].clone();
    p
}

#[tokio::test]
async fn scripts_read_json_and_give_json_from_one_step_to_the_next() {
    let e = env(two_agents()).await;
    let f = suite(
        "Calcul",
        json!({ "champs": [{ "nom": "n", "type": "nombre" }] }),
        vec![
            python(
                "Double",
                "import json,sys\nv = json.load(sys.stdin)\nprint(json.dumps({'n': v['entree']['n'] * 2, 'cles': sorted(v)}))",
            ),
            etape(
                "Texte",
                "script",
                json!({ "langage": "javascript", "entree": "{{ double.sortie.n }}",
                "code": "let t='';process.stdin.on('data',d=>t+=d).on('end',()=>console.log('n vaut '+t+\" l'été\"))" }),
            ),
            etape(
                "Casse",
                "script",
                json!({ "code": "echo avant; echo 'Error: raté' >&2; exit 3" }),
            ),
        ],
    );
    let r = e.mener(f, json!({ "n": "21" })).await;
    assert_eq!(
        passage(&r, "Double")["sortie"],
        json!({ "n": 42, "cles": ["depart", "entree", "precedent"] })
    );
    assert_eq!(passage(&r, "Texte")["sortie"], "n vaut 42 l'été");
    assert_eq!(passage(&r, "Texte")["entree"]["entree"], 42);
    // Sans branche « erreur », l'échec d'une étape est celui du flux.
    assert_eq!(r["etat"], "echouee");
    let attendu = "« Casse » : Le script a fini avec le code 3.\nError: raté\navant";
    assert_eq!(r["erreur"], attendu);
    assert_eq!(passage(&r, "Casse")["etat"], "echouee");
    assert_eq!(r["origine"], json!({ "genre": "main" }));
    // Il est gardé : une autre lecture du disque le retrouve.
    let journal = e.state.store().journal(&e.project).unwrap();
    let range = journal
        .flux_execution(r["id"].as_str().unwrap())
        .unwrap()
        .unwrap();
    assert!(range.finie);
}

#[tokio::test]
async fn an_agent_step_uses_a_project_agent_a_copy_or_a_structured_answer() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    let f = suite(
        "Relais",
        json!({ "champs": [{ "nom": "sujet" }] }),
        vec![
            etape(
                "Rédige",
                "agent",
                json!({ "agent": "critique", "consigne": "dis:un poème sur {{ entree.sujet }}" }),
            ),
            etape(
                "Juge",
                "agent",
                json!({ "agent": "Critique", "neuf": true,
                "consigne": "dis:Mon avis : {\"bon\": \"oui\", \"note\": 8}",
                "champs": [{ "nom": "bon", "type": "case" }, { "nom": "note", "type": "nombre" }] }),
            ),
            resultat("{{ rédige.sortie }}, noté {{ juge.sortie.note }}"),
        ],
    );
    let r = e.mener(f, json!({ "sujet": "la mer" })).await;
    assert_eq!(r["sortie"], "un poème sur la mer, noté 8", "{r}");
    assert_eq!(
        passage(&r, "Juge")["sortie"],
        json!({ "bon": true, "note": 8 })
    );
    // L'étape dit dans quel message l'agent répond, et l'interface l'a su.
    let message = passage(&r, "Rédige")["message"].clone();
    c.expect("suivi", |v| {
        v["type"] == "flux"
            && v["executions"][0]["etapes"]
                .to_string()
                .contains(message.as_str().unwrap())
    })
    .await;
    // Un canal garde la conversation du flux ; les autres agents n'ont rien reçu.
    let h = e.quiet().await;
    let canal = h["channels"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "Flux · Relais")
        .unwrap();
    let dits = in_channel(&h, canal["id"].as_str().unwrap());
    let auteurs: Vec<&str> = dits.iter().map(|(a, _)| a.as_str()).collect();
    assert_eq!(
        auteurs,
        ["Flux « Relais »", "Critique", "Flux « Relais »", "Juge"]
    );
    // L'agent jetable est parti, le vrai est resté.
    let noms: Vec<Value> = e.agents_now().iter().map(|a| a["name"].clone()).collect();
    assert_eq!(noms, ["Assistant", "Critique"]);
}

#[tokio::test]
async fn an_answer_that_does_not_fit_is_asked_again_then_fails() {
    let e = env(two_agents()).await;
    let f = suite(
        "Forme",
        json!({}),
        vec![etape(
            "Juge",
            "agent",
            json!({
        "agent": "Critique", "consigne": "bonjour", "champs": [{ "nom": "bon", "type": "case" }] }),
        )],
    );
    let r = e.mener(f, json!({})).await;
    assert_eq!(r["etat"], "echouee");
    assert!(
        r["erreur"]
            .as_str()
            .unwrap()
            .contains("n'a pas la forme demandée"),
        "{r}"
    );
    let h = e.quiet().await;
    assert_eq!(texts(&h, "Critique").len(), 2, "redemandée une fois");
}

#[tokio::test]
async fn branches_run_at_the_same_time_and_meet() {
    let e = env(two_agents()).await;
    // Chaque branche attend le fichier de l'autre : l'une après l'autre, elles
    // ne finiraient jamais.
    let croise = |a: &str, b: &str| json!({ "delai": 20, "code": format!("touch {a}; while [ ! -e {b} ]; do sleep 0.02; done; echo {a}") });
    let mut f = suite(
        "Croisé",
        json!({}),
        vec![
            etape("Un", "script", croise("un", "deux")),
            etape("Deux", "script", croise("deux", "un")),
            etape("Réunir", "reunir", json!({})),
            etape(
                "Pair",
                "condition",
                json!({ "tests": [{ "valeur": "{{ un.sortie }}", "test": "est", "attendu": "un" }] }),
            ),
            etape("Jamais", "script", json!({ "code": "touch jamais" })),
            resultat("{{ réunir.sortie }}"),
        ],
    );
    relier(
        &mut f,
        &[
            ("Départ", "sortie", "Un"),
            ("Départ", "sortie", "Deux"),
            ("Un", "sortie", "Réunir"),
            ("Deux", "sortie", "Réunir"),
            ("Réunir", "sortie", "Pair"),
            ("Pair", "oui", "Résultat"),
            ("Pair", "non", "Jamais"),
        ],
    );
    let r = e.mener(f, json!({})).await;
    assert_eq!(r["etat"], "reussie", "{r}");
    assert_eq!(r["sortie"], json!({ "un": "un", "deux": "deux" }));
    // Ce qui arrive à une étape se lit tel quel dans le suivi.
    assert_eq!(passage(&r, "Réunir")["entree"], r["sortie"]);
    assert_eq!(passage(&r, "Pair")["branche"], "oui");
    assert_eq!(passage(&r, "Jamais")["etat"], Value::Null);
}

#[tokio::test]
async fn a_loop_repeats_until_its_test_or_its_last_turn() {
    let e = env(two_agents()).await;
    let boucle = |params: Value| {
        let mut f = suite(
            "Boucle",
            json!({}),
            vec![
                etape("Tour", "boucle", params),
                python(
                    "Essai",
                    "import json,sys\nt = json.load(sys.stdin)['tour']['sortie']\nprint(json.dumps({'n': t['tour'], 'e': t.get('element')}))",
                ),
                resultat("{{ tour.sortie }}"),
            ],
        );
        relier(
            &mut f,
            &[
                ("Départ", "sortie", "Tour"),
                ("Tour", "encore", "Essai"),
                ("Essai", "sortie", "Tour"),
                ("Tour", "fini", "Résultat"),
            ],
        );
        f
    };
    let test = json!([{ "valeur": "{{ essai.sortie.n }}", "test": "plus_grand", "attendu": 1 }]);
    let r = e
        .mener(boucle(json!({ "tours": 5, "tests": test })), json!({}))
        .await;
    assert_eq!(r["sortie"]["tours"], 2, "{r}");
    let x = r["id"].as_str().unwrap();
    let dit = e
        .ok("a1", "etat_execution", json!({ "execution": x }))
        .await;
    assert!(dit.contains("- Essai : finie (2 fois)"), "{dit}");
    assert_eq!(r["sortie"]["arret"], "test");
    assert_eq!(passage(&r, "Essai")["fois"], 2);
    let mut f = boucle(json!({ "liste": "a\nb\nc" }));
    f["nom"] = json!("Liste");
    let r = e.mener(f, json!({})).await;
    assert_eq!(r["sortie"]["arret"], "tours");
    let elements: Vec<&Value> = r["sortie"]["resultats"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| &r["e"])
        .collect();
    assert_eq!(elements, ["a", "b", "c"]);
}

#[tokio::test]
async fn an_error_takes_its_own_branch_and_a_step_can_try_again() {
    let e = env(two_agents()).await;
    let mut f = suite(
        "Reprise",
        json!({}),
        vec![
            etape(
                "Fragile",
                "script",
                json!({ "essais": 3, "code": "echo x >> essais; [ $(wc -l < essais) -ge 3 ] && echo bon" }),
            ),
            etape("Raté", "script", json!({ "code": "echo non >&2; exit 1" })),
            resultat("{{ fragile.sortie }} puis {{ raté.erreur }}"),
        ],
    );
    relier(
        &mut f,
        &[
            ("Départ", "sortie", "Fragile"),
            ("Fragile", "sortie", "Raté"),
            ("Raté", "erreur", "Résultat"),
        ],
    );
    let r = e.mener(f, json!({})).await;
    assert_eq!(r["etat"], "reussie", "{r}");
    assert_eq!(
        r["sortie"],
        "bon puis Le script a fini avec le code 1.\nnon"
    );
}

#[tokio::test]
async fn stopping_kills_the_script_and_the_throwaway_agent() {
    let e = env(two_agents()).await;
    let mut f = suite(
        "Long",
        json!({}),
        vec![
            etape(
                "Script",
                "script",
                json!({ "code": "echo $$ > pid; sleep 300 & wait" }),
            ),
            etape(
                "Agent",
                "agent",
                json!({ "harness": "opencode", "consigne": "lent" }),
            ),
        ],
    );
    relier(
        &mut f,
        &[
            ("Départ", "sortie", "Script"),
            ("Départ", "sortie", "Agent"),
        ],
    );
    let id = e.flux(f);
    let x = e.lancer(&id, json!({})).await;
    e.recit_ou(&x, "deux étapes en cours", |r| {
        r["etapes"].to_string().contains("\"message\"")
    })
    .await;
    let pid = e.salle_fichier("pid").await;
    assert_eq!(e.agents_now().len(), 3);
    let (statut, _) = e
        .flux_api("POST", &format!("flux/executions/{x}/arreter"), json!({}))
        .await;
    assert_eq!(statut, 204);
    let r = e.fini(&x).await;
    assert_eq!(r["etat"], "arretee");
    assert_eq!(passage(&r, "Script")["etat"], "arretee");
    let groupe = std::path::PathBuf::from(format!("/proc/{}", pid.trim()));
    for _ in 0..100 {
        if !groupe.exists() && e.agents_now().len() == 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(!groupe.exists(), "le script vit encore");
    assert_eq!(e.agents_now().len(), 2, "l'agent jetable est parti");
    // Arrêter ce qui est fini ne gêne personne.
    let (statut, _) = e
        .flux_api("POST", &format!("flux/executions/{x}/arreter"), json!({}))
        .await;
    assert_eq!(statut, 204);
}

impl Env {
    fn lire_fichier(&self, nom: &str) -> Option<String> {
        std::fs::read_to_string(self.travail().join(nom)).ok()
    }

    /// Un fichier du dossier de travail, une fois écrit.
    pub(crate) async fn salle_fichier(&self, nom: &str) -> String {
        for _ in 0..200 {
            if let Some(t) = self.lire_fichier(nom).filter(|t| !t.is_empty()) {
                return t;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!("{nom} n'a pas été écrit");
    }
}

#[tokio::test]
async fn a_flow_asks_the_human_waits_and_goes_on() {
    let e = env(two_agents()).await;
    let mut f = suite(
        "Question",
        json!({}),
        vec![
            etape(
                "Âge",
                "saisie",
                json!({ "texte": "Quel âge ?", "carte": true, "champs": [{ "nom": "age", "type": "nombre" }] }),
            ),
            etape(
                "Accord",
                "validation",
                json!({ "texte": "{{ âge.sortie.age }} ans, bon ?" }),
            ),
            resultat("non : {{ accord.sortie.commentaire }}"),
        ],
    );
    relier(
        &mut f,
        &[
            ("Départ", "sortie", "Âge"),
            ("Âge", "sortie", "Accord"),
            ("Accord", "refuse", "Résultat"),
        ],
    );
    let id = e.flux(f);
    let x = e.lancer(&id, json!({})).await;
    let r = e
        .recit_ou(&x, "question", |r| r["demandes"].is_array())
        .await;
    let d = r["demandes"][0].clone();
    assert_eq!(
        (&d["genre"], &d["texte"]),
        (&json!("saisie"), &json!("Quel âge ?"))
    );
    let etape = d["etape"].as_str().unwrap();
    // Une carte pose la question sur le canevas.
    let cartes = |e: &Env| {
        e.salle().read(|doc| {
            ops::elements_of(doc, "root")
                .into_iter()
                .filter_map(|id| binome_core::cartes::lire(doc, &id).ok())
                .filter_map(|c| c.manifeste.demande_flux)
                .collect::<Vec<_>>()
        })
    };
    assert_eq!(cartes(&e), [(x.clone(), etape.to_string())]);
    // Une réponse qui ne va pas est expliquée, la question reste.
    let (statut, texte) = e.repondre(&x, etape, json!({ "age": "vieux" })).await;
    assert_eq!(
        (statut, texte),
        (409, json!("« age » : il faut un nombre."))
    );
    assert_eq!(e.repondre(&x, etape, json!({ "age": "42" })).await.0, 204);
    let r = e
        .recit_ou(&x, "validation", |r| {
            r["demandes"][0]["genre"] == "validation"
        })
        .await;
    assert_eq!(r["demandes"][0]["texte"], "42 ans, bon ?");
    assert!(cartes(&e).is_empty(), "la carte part avec la question");
    let etape = r["demandes"][0]["etape"].as_str().unwrap();
    assert_eq!(e.repondre(&x, etape, json!({})).await.0, 409);
    let refus = json!({ "accepte": false, "commentaire": "trop vieux" });
    assert_eq!(e.repondre(&x, etape, refus.clone()).await.0, 204);
    assert_eq!(e.fini(&x).await["sortie"], "non : trop vieux");
    let (statut, texte) = e.repondre(&x, etape, refus).await;
    assert_eq!(
        (statut, texte),
        (409, json!("Cette question n'attend plus de réponse."))
    );
}

#[tokio::test]
async fn a_flow_reads_writes_and_publishes_on_the_canvas() {
    let e = env(two_agents()).await;
    let note = e
        .salle()
        .edit(&humain(), "note", |d| {
            ops::create_note(d, "root", 0.0, 0.0, "Pain")
        })
        .unwrap();
    e.ecrire_fichier("liste.txt", "du lait");
    let f = suite(
        "Canevas",
        json!({}),
        vec![
            etape("Note", "lire", json!({ "element": note })),
            etape("Fichier", "lire", json!({ "fichier": "liste.txt" })),
            etape(
                "Pose",
                "afficher",
                json!({ "titre": "Courses", "texte": "{{ note.sortie.texte }} et {{ fichier.sortie }}" }),
            ),
            etape(
                "Ajoute",
                "afficher",
                json!({ "element": note, "ajouter": true, "texte": "Beurre" }),
            ),
            etape(
                "Envoi",
                "publier",
                json!({ "sujet": "projet/courses", "donnees": "{\"n\": 2, \"x\": \"{{ fichier.sortie }}\"}" }),
            ),
        ],
    );
    let id = e.flux(f);
    for _ in 0..2 {
        let x = e.lancer(&id, json!({})).await;
        let r = e.fini(&x).await;
        assert_eq!(r["etat"], "reussie", "{r}");
        assert_eq!(r["sortie"]["donnees"], json!({ "n": 2, "x": "du lait" }));
    }
    let textes: Vec<String> = e.salle().read(|d| {
        ops::elements_of(d, "root")
            .iter()
            .map(|id| ops::element_info(d, id).unwrap().text)
            .collect()
    });
    assert_eq!(textes.len(), 2, "la même note resservie : {textes:?}");
    assert!(textes.contains(&"Pain\n\nBeurre\n\nBeurre".to_string()));
    assert!(textes.contains(&"Courses\n\nPain\n\nBeurre et du lait".to_string()));
    let dit = e.ok("a1", "lire_evenements", json!({})).await;
    assert!(dit.contains("Flux « Canevas »"), "{dit}");
}

#[tokio::test]
async fn a_model_answers_without_tools_from_a_local_server_or_a_bare_session() {
    let e = env_mcp(two_agents()).await;
    let f = suite(
        "Modèle",
        json!({}),
        vec![etape(
            "Trie",
            "modele",
            json!({
        "harness": "opencode", "modele": "", "consigne": "Réponds court.", "texte": "dis:{\"ok\": true}",
        "champs": [{ "nom": "ok", "type": "case" }] }),
        )],
    );
    let r = e.mener(f, json!({})).await;
    assert_eq!(r["sortie"], json!({ "ok": true }), "{r}");
    // Ni outils, ni dossier du projet.
    let sessions: Vec<Value> = std::fs::read_dir(e.bin.path())
        .unwrap()
        .flatten()
        .filter(|f| f.file_name().to_string_lossy().starts_with("session-"))
        .flat_map(|f| {
            std::fs::read_to_string(f.path())
                .unwrap()
                .lines()
                .map(|l| serde_json::from_str(l).unwrap())
                .collect::<Vec<Value>>()
        })
        .collect();
    let nue = sessions.last().unwrap();
    assert_eq!(nue["mcpServers"], json!([]));
    assert!(!nue["cwd"].as_str().unwrap().contains(&e.project));
    let f = suite(
        "Absent",
        json!({}),
        vec![etape(
            "Trie",
            "modele",
            json!({ "serveur": "ollama", "modele": "x", "texte": "?" }),
        )],
    );
    let r = e.mener(f, json!({})).await;
    assert_eq!(
        r["erreur"],
        "« Trie » : Le serveur de modèles « ollama » ne répond pas."
    );
}

#[tokio::test]
async fn flows_wait_their_turn_and_call_each_other_within_limits() {
    let e = env(two_agents()).await;
    let store = e.state.store().clone();
    let mut s = store.settings().unwrap();
    (s.flow_limit, s.flow_depth) = (1, 1);
    store.save_settings(&s).unwrap();
    let lent = e.flux(suite(
        "Lent",
        json!({}),
        vec![etape(
            "Attend",
            "script",
            json!({ "code": "while [ ! -e feu ]; do sleep 0.02; done" }),
        )],
    ));
    let un = e.lancer(&lent, json!({})).await;
    e.recit_ou(&un, "en cours", |r| r["etat"] == "en-cours")
        .await;
    let deux = e.lancer(&lent, json!({})).await;
    assert_eq!(e.recit(&deux).await["etat"], "attente");
    e.ecrire_fichier("feu", "vert");
    assert_eq!(e.fini(&un).await["etat"], "reussie");
    assert_eq!(e.fini(&deux).await["etat"], "reussie");

    e.flux(suite(
        "Fond",
        json!({ "champs": [{ "nom": "x" }] }),
        vec![resultat("fond {{ entree.x }}")],
    ));
    e.flux(suite(
        "Milieu",
        json!({}),
        vec![etape(
            "Appel",
            "sous_flux",
            json!({ "flux": "Fond", "entree": { "x": "é" } }),
        )],
    ));
    let haut = suite(
        "Haut",
        json!({}),
        vec![etape("Appel", "sous_flux", json!({ "flux": "Milieu" }))],
    );
    let milieu = e.lancer("Milieu", json!({})).await;
    assert_eq!(e.fini(&milieu).await["sortie"], "fond é");
    let r = e.mener(haut, json!({})).await;
    assert_eq!(r["etat"], "echouee");
    assert!(
        r["erreur"].as_str().unwrap().contains("sur 1 niveaux"),
        "{r}"
    );
}

#[tokio::test]
async fn a_single_step_is_tried_with_sample_values() {
    let e = env(two_agents()).await;
    let f = suite(
        "Essai",
        json!({}),
        vec![
            etape("Avant", "script", json!({ "code": "touch avant" })),
            etape(
                "Après",
                "script",
                json!({ "entree": "{{ avant.sortie.n }}{{ precedent }}{{ entree.x }}", "code": "cat" }),
            ),
        ],
    );
    let id = e.flux(f);
    let noeuds = e.salle().read(|d| doc::trouver(d, &id).unwrap().flux);
    let essayer = |nom: &str, valeurs: Value| {
        let n = noeuds.nomme(nom).unwrap().id.clone();
        let chemin = format!("flux/{id}/etapes/{n}/essayer");
        let e = &e;
        async move { e.flux_api("POST", &chemin, valeurs).await }
    };
    let (statut, r) = essayer(
        "Après",
        json!({ "entree": { "x": "c" }, "precedent": "b", "etapes": { "Avant": { "n": "a" } } }),
    )
    .await;
    assert_eq!(statut, 200, "{r}");
    let x = r["execution"].as_str().unwrap();
    let r = e.fini(x).await;
    assert_eq!(r["sortie"], "abc", "{r}");
    assert_eq!(r["origine"]["genre"], "essai");
    assert!(
        e.lire_fichier("avant").is_none(),
        "seule l'étape essayée s'exécute"
    );
    // L'essai ne se mêle pas à l'historique.
    assert_eq!(
        e.flux_api("GET", &format!("flux/executions?flux={id}"), Value::Null)
            .await
            .1,
        json!([])
    );
    assert_eq!(essayer("Départ", json!({})).await.0, 409);
}

#[tokio::test]
async fn an_agent_writes_a_flow_the_human_validates_it_then_the_agent_calls_it() {
    let e = env_mcp(two_agents()).await;
    let mut c = e.join("Maître").await;
    let f = suite(
        "Compter les mots",
        json!({ "champs": [{ "nom": "texte" }], "declencheurs": [{ "genre": "outil" }] }),
        vec![python(
            "Compte",
            "import json,sys\nprint(len(json.load(sys.stdin)['entree']['texte'].split()))",
        )],
    );
    let mut faux = f.clone();
    faux["noeuds"][1]["params"]["code"] = json!("");
    let dit = e.fails("a1", "creer_flux", json!({ "flux": faux })).await;
    assert_eq!(
        dit,
        "Le flux n'est pas enregistré, il a des erreurs :\n- « Compte » : Écris le script."
    );
    let dit = e.ok("a1", "creer_flux", json!({ "flux": f })).await;
    assert!(
        dit.starts_with("Flux « Compter les mots » créé. L'humain doit le valider"),
        "{dit}"
    );
    let dit = e.fails("a1", "creer_flux", json!({ "flux": f })).await;
    assert!(dit.starts_with("Un flux s'appelle déjà"), "{dit}");
    let dit = e
        .fails(
            "a1",
            "lancer_flux",
            json!({ "nom": "Compter les mots", "entree": { "texte": "a b" } }),
        )
        .await;
    assert!(dit.contains("l'humain doit le valider"), "{dit}");
    let outils = |v: &Value| {
        tool_names(v)
            .into_iter()
            .filter(|n| n == "flux_compter-les-mots")
            .count()
    };
    let lister = json!({ "jsonrpc": "2.0", "id": 4, "method": "tools/list" });
    assert_eq!(outils(&e.rpc("a1", lister.clone()).await), 0);
    let id = e
        .salle()
        .read(|d| doc::trouver(d, "compter les mots").unwrap().id);
    assert_eq!(
        e.flux_api(
            "POST",
            &format!("flux/{id}/lancer"),
            json!({ "entree": { "texte": "a" } })
        )
        .await
        .0,
        409
    );
    assert_eq!(
        e.flux_api("POST", &format!("flux/{id}/valider"), json!(humain()))
            .await
            .0,
        204
    );
    let liste = e.rpc("a1", lister).await;
    assert_eq!(outils(&liste), 1);
    let sien = liste["result"]["tools"]
        .as_array()
        .unwrap()
        .last()
        .unwrap()
        .clone();
    assert_eq!(sien["inputSchema"]["required"], json!(["texte"]));
    // Le vrai chemin : le harness appelle l'outil et l'agent reçoit le résultat.
    c.say(r#"outil:json flux_compter-les-mots {"texte": "un deux trois"}"#)
        .await;
    let r = c.expect("réponse", is_message("Assistant", "done")).await;
    assert_eq!(r["message"]["text"], "Outil : 3");
    assert_eq!(
        e.fails("a1", "flux_compter-les-mots", json!({})).await,
        "Entrée du flux « Compter les mots » : « texte » manque."
    );
    let dit = e.ok("a1", "lister_flux", json!({})).await;
    assert!(
        dit.contains("- Compter les mots Se lance par : appel d'un agent. Entrée :"),
        "{dit}"
    );
    assert!(
        dit.contains("(réussie).") && dit.contains("modele:tester-puis-corriger"),
        "{dit}"
    );
    let dit = e.ok("a1", "etat_execution", json!({})).await;
    let x = dit.split_whitespace().nth(1).unwrap().to_string();
    let dit = e
        .ok("a1", "etat_execution", json!({ "execution": x }))
        .await;
    assert!(
        dit.ends_with(": réussie.\n- Compte : finie : 3\nRésultat : 3"),
        "{dit}"
    );
    assert!(
        e.fails("a1", "arreter_execution", json!({ "execution": x }))
            .await
            .contains("ne tourne pas")
    );
    // Ce qu'il relit se réécrit tel quel ; il faut le valider à nouveau.
    let lu = e
        .ok("a1", "lire_flux", json!({ "nom": "Compter les mots" }))
        .await;
    let dit = e
        .ok("a2", "modifier_flux", json!({ "nom": id, "flux": lu }))
        .await;
    assert!(
        dit.starts_with("Flux « Compter les mots » modifié. L'humain doit"),
        "{dit}"
    );
    let fiche = e.salle().read(|d| doc::trouver(d, &id).unwrap());
    assert!(fiche.a_valider);
    assert_eq!(fiche.auteur_nom, "Critique");
    // Une copie lisible du flux suit.
    let copie = e
        .data
        .path()
        .join(&e.project)
        .join("flux/compter-les-mots.json");
    for _ in 0..100 {
        if copie.exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(std::fs::read_to_string(copie).unwrap().contains("Compte"));
}

#[tokio::test]
async fn a_flow_open_to_agents_can_be_approved_in_advance() {
    let e = env(two_agents()).await;
    e.sans_validation();
    let f = suite("Écho", json!({}), vec![resultat("ok")]);
    let dit = e.ok("a1", "creer_flux", json!({ "flux": f })).await;
    assert_eq!(dit, "Flux « Écho » créé.");
    let dit = e.fails("a1", "lancer_flux", json!({ "nom": "écho" })).await;
    assert!(dit.contains("n'est pas ouvert aux agents"), "{dit}");
    let mut f = f;
    f["noeuds"][0]["params"] = json!({ "declencheurs": [{ "genre": "outil" }] });
    e.ok("a1", "modifier_flux", json!({ "nom": "écho", "flux": f }))
        .await;
    assert_eq!(
        e.ok("a1", "lancer_flux", json!({ "nom": "écho" })).await,
        "ok"
    );
}

#[tokio::test]
async fn a_flow_judges_the_end_of_a_turn_and_sends_the_agent_back() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    // Il refuse tant que la réponse ne contient pas « Reçu ».
    let mut f = suite(
        "Relire",
        json!({ "declencheurs": [{ "genre": "fin_de_tour", "agent": "Assistant", "renvois": 1 }] }),
        vec![
            etape(
                "Bon",
                "condition",
                json!({ "tests": [{ "valeur": "{{ entree.reponse }}", "test": "contient", "attendu": "parfait" }] }),
            ),
            resultat("bien"),
            etape(
                "Refus",
                "resultat",
                json!({ "refus": true, "valeur": "dis:c'est parfait" }),
            ),
        ],
    );
    relier(
        &mut f,
        &[
            ("Départ", "sortie", "Bon"),
            ("Bon", "oui", "Résultat"),
            ("Bon", "non", "Refus"),
        ],
    );
    let id = e.flux(f.clone());
    c.say("dis:à moitié").await;
    let vus = c
        .until("la reprise", |v| {
            is_message("Assistant", "done")(v) && v["message"]["text"] != "à moitié"
        })
        .await;
    // Il n'a pas été déclaré libre entre les deux.
    let libre = vus.iter().any(|v| is_state("a1", "idle")(v));
    assert!(!libre, "{:?}", kinds(&vus));
    let h = e.quiet().await;
    let renvoi = texts(&h, "Flux « Relire »");
    assert_eq!(renvoi, ["@Assistant dis:c'est parfait"]);
    let r = e.executions(&id, 2).await;
    assert_eq!(
        (&r[0]["etat"], &r[1]["etat"]),
        (&json!("reussie"), &json!("refusee"))
    );
    // L'autre agent n'est pas relu.
    c.say("@Critique bonjour").await;
    e.quiet().await;
    assert_eq!(e.executions(&id, 2).await.len(), 2);
    // Refusé encore après la reprise permise : l'humain tranche.
    e.salle()
        .edit(&humain(), "flux", |d| {
            let mut f = f.clone();
            f["noeuds"][3]["params"]["valeur"] = json!("dis:raté");
            doc::remplacer(d, &id, &Flux::lire(&f).unwrap())
        })
        .unwrap();
    c.say("dis:bof").await;
    let avis = c
        .expect("avis", |v| {
            v["type"] == "message" && v["message"]["authorName"] == "Binome"
        })
        .await;
    let avis = avis["message"]["text"].as_str().unwrap();
    assert!(avis.starts_with("Le flux « Relire » refuse encore la réponse de Assistant après 1 reprise : à toi de voir."), "{avis}");
}

#[tokio::test]
async fn code_leaves_only_if_the_flow_before_a_push_accepts() {
    let e = env(two_agents()).await;
    let push = json!({ "depot": "d", "branche": "main", "commits": ["a"], "fichiers": ["x"] });
    let demander = |push: Value| e.flux_api("POST", "flux/avant-push?agent=a1", push);
    assert_eq!(
        demander(push.clone()).await.1,
        json!({ "accepte": true, "message": "" })
    );
    let mut f = suite(
        "Garde",
        json!({ "declencheurs": [{ "genre": "avant_push" }] }),
        vec![
            etape(
                "Main",
                "condition",
                json!({ "tests": [{ "valeur": "{{ entree.branche }}", "test": "est", "attendu": "main" }] }),
            ),
            etape(
                "Refus",
                "resultat",
                json!({ "refus": true, "valeur": "{{ entree.agent }} n'écrit pas sur main." }),
            ),
            resultat("ok"),
        ],
    );
    relier(
        &mut f,
        &[
            ("Départ", "sortie", "Main"),
            ("Main", "oui", "Refus"),
            ("Main", "non", "Résultat"),
        ],
    );
    let id = e.flux(f);
    assert_eq!(
        demander(push.clone()).await.1,
        json!({ "accepte": false, "message": "Le flux « Garde » refuse cet envoi. Assistant n'écrit pas sur main." })
    );
    let mut ailleurs = push.clone();
    ailleurs["branche"] = json!("essai");
    assert_eq!(demander(ailleurs.clone()).await.1["accepte"], true);
    // Écrit par un agent et pas encore validé : rien ne part.
    e.salle()
        .edit(&humain(), "x", |d| {
            doc::signer(d, &id, Some(("a1", "Assistant")), true)
        })
        .unwrap();
    let r = demander(ailleurs).await.1;
    assert_eq!(r["accepte"], false);
    assert!(
        r["message"].as_str().unwrap().contains("doit le valider"),
        "{r}"
    );
}

#[tokio::test]
async fn a_command_starts_a_flow_and_its_result_comes_back_in_the_conversation() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    e.flux(suite(
        "Dire bonjour",
        json!({ "champs": [{ "nom": "qui" }], "declencheurs": [{ "genre": "commande" }] }),
        vec![resultat("Bonjour {{ entree.qui }} !")],
    ));
    c.say("/dire-bonjour à tous").await;
    let r = c
        .expect("résultat", |v| {
            v["message"]["authorName"] == "Flux « Dire bonjour »"
        })
        .await;
    assert_eq!(r["message"]["text"], "Bonjour à tous !");
    c.say("/dire-bonjour").await;
    let r = c
        .expect("refus", |v| {
            v["message"]["authorName"] == "Flux « Dire bonjour »"
        })
        .await;
    assert_eq!(
        r["message"]["text"],
        "Entrée du flux « Dire bonjour » : « qui » manque."
    );
    let h = e.quiet().await;
    assert!(
        texts(&h, "Assistant").is_empty(),
        "une commande ne réveille pas d'agent"
    );
}

#[tokio::test]
async fn an_event_an_element_or_a_file_starts_a_flow() {
    let e = env(two_agents()).await;
    let note = e
        .salle()
        .edit(&humain(), "note", |d| {
            ops::create_note(d, "root", 0.0, 0.0, "a")
        })
        .unwrap();
    // Ce qu'un flux écrit lui-même ne le relance pas.
    let trace = || {
        etape(
            "Trace",
            "script",
            json!({ "code": "echo x >> src-trace.txt" }),
        )
    };
    let ecrit = || {
        etape(
            "Note",
            "afficher",
            json!({ "element": note, "texte": "écrit" }),
        )
    };
    let quand = |nom: &str, d: Value, geste: Value, valeur: &str| {
        e.flux(suite(
            nom,
            json!({ "declencheurs": [d] }),
            vec![geste, resultat(valeur)],
        ))
    };
    let bus = quand(
        "Bus",
        json!({ "genre": "evenement", "sujet": "projet/feu" }),
        trace(),
        "{{ entree.donnees.couleur }}",
    );
    let element = quand(
        "Élément",
        json!({ "genre": "element", "element": note }),
        ecrit(),
        "{{ entree.texte }}",
    );
    let fichier = quand(
        "Fichier",
        json!({ "genre": "fichier", "motif": "src*.txt" }),
        trace(),
        "{{ entree.fichiers }}",
    );
    tokio::time::sleep(Duration::from_millis(600)).await;
    e.ok(
        "a1",
        "publier_evenement",
        json!({ "sujet": "projet/feu", "donnees": { "couleur": "vert" } }),
    )
    .await;
    assert_eq!(e.executions(&bus, 1).await[0]["sortie"], "vert");
    e.salle()
        .edit(&humain(), "déplacement", |d| {
            ops::move_element(d, &note, 5.0, 5.0)
        })
        .unwrap();
    e.salle()
        .edit(&humain(), "note", |d| {
            ops::set_element_text(d, &note, "bonjour")
        })
        .unwrap();
    assert_eq!(e.executions(&element, 1).await[0]["sortie"], "bonjour");
    // La trace du premier flux a lancé le troisième.
    let r = e.executions(&fichier, 1).await;
    assert!(
        r[0]["sortie"].as_str().unwrap().contains("src-trace.txt"),
        "{r:?}"
    );
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert_eq!(e.executions(&fichier, 1).await.len(), 1);
    assert_eq!(e.executions(&bus, 1).await.len(), 1);
    assert_eq!(
        e.executions(&element, 1).await.len(),
        1,
        "il ne se relance pas lui-même"
    );
    // Après un arrêt d'urgence, rien ne part seul.
    e.state.emergency_stop(Some(&e.project)).await;
    e.ok(
        "a1",
        "publier_evenement",
        json!({ "sujet": "projet/feu", "donnees": {} }),
    )
    .await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(e.executions(&bus, 1).await.len(), 1);
}

#[tokio::test]
async fn a_flow_is_stopped_with_everything_else_and_said_interrupted_after_a_restart() {
    let e = env(two_agents()).await;
    let id = e.flux(suite(
        "Long",
        json!({}),
        vec![etape("Dort", "script", json!({ "code": "sleep 300" }))],
    ));
    let x = e.lancer(&id, json!({})).await;
    e.recit_ou(&x, "en cours", |r| r["etat"] == "en-cours")
        .await;
    e.state.emergency_stop(Some(&e.project)).await;
    assert_eq!(e.fini(&x).await["etat"], "arretee");
    // L'humain relance lui-même : tout repart, avec la même entrée.
    let (statut, r) = e
        .flux_api(
            "POST",
            &format!("flux/executions/{x}/relancer"),
            json!({ "effets": true }),
        )
        .await;
    assert_eq!(statut, 200, "{r}");
    let y = r["execution"].as_str().unwrap().to_string();
    let r = e
        .recit_ou(&y, "en cours", |r| {
            r["etapes"].to_string().contains("en-cours")
        })
        .await;
    assert_eq!(r["etat"], "en-cours");
    // Un autre moteur ouvre le même projet : celui-ci est mort en route.
    let store = Store::open(e.data.path()).unwrap();
    store
        .save_snapshot(&e.project, &e.salle().read(|d| d.fork()))
        .unwrap();
    let autre = AppState::new(store, TOKEN);
    let salle = autre.room(&e.project).unwrap();
    let r = salle_recit(&autre, &e.project, &y);
    assert_eq!(r["etat"], "interrompue");
    assert!(r["etapes"].to_string().contains("arretee"));
    drop(salle);
}

fn salle_recit(s: &AppState, projet: &str, id: &str) -> Value {
    let j = s.store().journal(projet).unwrap();
    serde_json::from_str(&j.flux_execution(id).unwrap().unwrap().json).unwrap()
}

#[tokio::test]
async fn a_card_starts_only_the_flows_its_manifest_names() {
    let e = env(two_agents()).await;
    let f = e.flux(suite(
        "Tri",
        json!({ "champs": [{ "nom": "x" }] }),
        vec![resultat("{{ entree.x }}")],
    ));
    e.ok(
        "a1",
        "creer_carte",
        json!({ "titre": "Formulaire", "html": "<p>x</p>", "manifeste": { "flux": ["Tri"] } }),
    )
    .await;
    let carte = e.salle().read(|d| ops::elements_of(d, "root")[0].clone());
    let lancer = |nom: &str| {
        let corps = json!({ "nom": nom, "entree": { "x": "é" } });
        let chemin = format!("cartes/{carte}/flux");
        let e = &e;
        async move { e.flux_api("POST", &chemin, corps).await }
    };
    let (statut, r) = lancer("tri").await;
    assert_eq!(statut, 200, "{r}");
    let r = e.fini(r["execution"].as_str().unwrap()).await;
    assert_eq!(r["sortie"], "é");
    assert_eq!(
        r["origine"],
        json!({ "genre": "carte", "nom": "Formulaire" })
    );
    let (statut, r) = lancer("Autre").await;
    assert_eq!(statut, 403);
    assert_eq!(
        r,
        "La carte n'a pas le droit de lancer « Autre » : ajoute-le à manifeste.flux."
    );
    assert_eq!(e.executions(&f, 1).await.len(), 1);
}

#[tokio::test]
async fn flows_are_checked_and_shared_between_projects() {
    let e = env(two_agents()).await;
    let f = suite(
        "À garder",
        json!({}),
        vec![etape("Vide", "script", json!({}))],
    );
    let (statut, r) = e.flux_api("POST", "flux/verifier", f.clone()).await;
    assert_eq!(statut, 200, "{r}");
    assert_eq!(r["problemes"][0]["champ"], "code");
    assert_eq!(r["problemes"][0]["grave"], true);
    assert_eq!(r["places"].as_object().unwrap().len(), 2);
    assert_eq!(
        e.flux_api("POST", "flux/verifier", json!({ "nom": "" }))
            .await
            .0,
        400
    );
}

#[tokio::test]
async fn a_script_runs_in_a_container_like_the_recipes() {
    let e = env_container(two_agents(), ContainerPref::Auto, &["podman"]).await;
    let r = e
        .mener(
            suite(
                "Boîte",
                json!({}),
                vec![python("Dedans", "print('dedans')")],
            ),
            json!({}),
        )
        .await;
    let mut log = String::new();
    for _ in 0..100 {
        log = std::fs::read_to_string(e.bin.path().join("moteur.log")).unwrap();
        if log.lines().any(|l| l.contains("podman rm")) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let run = log
        .lines()
        .find(|l| l.contains(" run ") && l.contains("python3"))
        .unwrap_or_else(|| panic!("{r} {log}"));
    assert!(
        run.contains(" -i ") && run.contains("exec python3 -c 'print('\\''dedans'\\'')'"),
        "{run}"
    );
    assert!(
        log.lines().any(|l| l.contains("podman rm")),
        "le conteneur est retiré : {log}"
    );
}

/// Un serveur de modèles qui répète la question (API compatible OpenAI).
async fn perroquet() -> &'static str {
    use axum::routing::{get, post};
    let app = axum::Router::new()
        .route("/v1/models", get(|| async { axum::Json(json!({ "data": [{ "id": "petit" }] })) }))
        .route(
            "/v1/chat/completions",
            post(|axum::Json(q): axum::Json<Value>| async move {
                let dits: Vec<&str> = q["messages"].as_array().unwrap().iter().map(|m| m["content"].as_str().unwrap()).collect();
                let texte = format!("{} : {}", q["model"].as_str().unwrap(), dits.join(" / "));
                axum::Json(json!({ "choices": [{ "message": { "role": "assistant", "content": texte } }] }))
            }),
        );
    let ecoute = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/v1", ecoute.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(ecoute, app).await });
    Box::leak(url.into_boxed_str())
}

#[tokio::test]
async fn a_model_of_a_local_server_answers_directly() {
    let spec = LocalServerSpec {
        id: "ollama",
        name: "Ollama",
        base_url: perroquet().await,
        key_file: None,
    };
    let e = env_container_with_servers(two_agents(), vec![spec]).await;
    let f = suite(
        "Local",
        json!({}),
        vec![etape(
            "Trie",
            "modele",
            json!({
        "serveur": "ollama", "modele": "petit", "consigne": "Court.", "texte": "Quoi ?" }),
        )],
    );
    let r = e.mener(f, json!({})).await;
    assert_eq!(r["sortie"], "petit : Court. / Quoi ?", "{r}");
}
