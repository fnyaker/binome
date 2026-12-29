//! Ce qu'un back-end demande à Binome (`docs/back-end.md` § 4) : les mêmes
//! droits et les mêmes limites que la page de sa carte.

use super::flux::{etape, resultat, suite};
use super::securite::app_approval;
use super::*;

/// `op` fait une opération ; `rafale` en fait beaucoup d'un coup, et compte les
/// refus pour excès.
const PYTHON: &str = r#"
import binome, json, queue

@binome.repondre_a("op")
def op(d):
    return binome._operation(d.pop("op"), **d)

@binome.repondre_a("rafale")
def rafale(d):
    nom, reponses, lignes = d.pop("op"), [], []
    for _ in range(100):
        n = next(binome._numeros)
        binome._attentes[n] = queue.Queue(1)
        reponses.append(binome._attentes[n])
        lignes.append(json.dumps({"n": n, "op": nom, "args": d}) + "\n")
    # D'un seul envoi : une machine lente les étalerait sur plus d'une seconde.
    with binome._ecriture:
        binome._socket.sendall("".join(lignes).encode())
    trop = "Trop d'appels : 50 par seconde au plus."
    return sum(r.get().get("erreur") == trop for r in reponses)
"#;

const REPONDEUR: &str = r#"
import binome, time

@binome.repondre("prix")
def prix(d):
    return d["n"] * 3
"#;

struct Carte(Env, String);

impl Carte {
    async fn avec(manifeste: Value) -> Carte {
        let e = Env::avec_moteur().await;
        for sorte in ["backend", "card"] {
            app_approval(&e, sorte, "auto");
        }
        let mut m = manifeste;
        m["backend"] = json!({ "langage": "python" });
        let id = e.carte_backend(PYTHON, m).await;
        Carte(e, id)
    }

    async fn faire(&self, args: Value) -> Value {
        let (statut, v) = self.0.backend(&self.1, "op", args.clone()).await;
        assert_eq!(statut, 200, "{args} : {v}");
        v["donnees"].clone()
    }

    async fn refus(&self, args: Value) -> String {
        let (statut, v) = self.0.backend(&self.1, "op", args.clone()).await;
        assert_eq!(statut, 502, "{args} : {v}");
        // Python nomme l'erreur.
        let dit = v.as_str().unwrap();
        dit.strip_prefix("Erreur: ").unwrap_or(dit).to_string()
    }
}

#[tokio::test]
async fn a_backend_reads_and_writes_what_its_card_may() {
    let c = Carte::avec(json!({
        "fichiers": ["notes/*"], "fichiersEcrits": ["sortie/*"], "memoire": true,
    }))
    .await;
    c.0.ecrire_fichier("notes/a.md", "bonjour");
    c.0.ecrire_fichier("notes/b.bin", [0u8, 255, 1]);
    c.0.ecrire_fichier("notes/plein.txt", vec![b'a'; 524_288]);
    c.0.ecrire_fichier("notes/gros.txt", vec![b'a'; 524_289]);
    let lire = |chemin: &str| json!({ "op": "fichiers.lire", "chemin": chemin });
    assert_eq!(
        c.faire(lire("notes/a.md")).await,
        json!({ "sorte": "texte", "texte": "bonjour" })
    );
    assert_eq!(
        c.faire(lire("notes/b.bin")).await,
        json!({ "sorte": "binaire", "base64": "AP8B" })
    );
    let plein = c.faire(lire("notes/plein.txt")).await;
    assert_eq!(plein["texte"].as_str().unwrap().len(), 524_288);
    let gros = c.refus(lire("notes/gros.txt")).await;
    assert!(gros.contains("Fichier de plus de 512 Kio"), "{gros}");
    c.refus(lire("ailleurs.txt")).await;
    let liste = c
        .faire(json!({ "op": "fichiers.lister", "motif": "notes/*.md" }))
        .await;
    assert_eq!(liste, json!([{ "chemin": "notes/a.md", "taille": 7 }]));
    let ecrire = |chemin: &str| json!({ "op": "fichiers.ecrire", "chemin": chemin, "texte": "x" });
    assert_eq!(c.faire(ecrire("sortie/r.txt")).await, Value::Null);
    assert_eq!(c.0.salle_fichier("sortie/r.txt").await, "x");
    c.refus(ecrire("notes/a.md")).await;

    let note = json!({ "op": "memoire.retenir", "titre": "Prix", "texte": "Trois euros" });
    let note = c.faire(note).await["id"].as_str().unwrap().to_string();
    assert!(!note.is_empty());

    let inconnue = c.refus(json!({ "op": "tout.effacer" })).await;
    assert_eq!(
        inconnue,
        "Opération inconnue pour un back-end : « tout.effacer »."
    );
}

#[tokio::test]
async fn a_backend_touches_only_the_elements_its_card_names() {
    let c = Carte::avec(json!({})).await;
    let autre = c.0.carte_backend(PYTHON, json!({})).await;
    let lire = |id: &str| json!({ "op": "canevas.lire", "id": id });
    let modifier = |id: &str| json!({ "op": "canevas.modifier", "id": id, "champs": { "x": 40 } });
    let dit = c.refus(lire(&autre)).await;
    assert!(dit.contains("ajoute-le à manifeste.lit"), "{dit}");
    let note = c.0.ok("a1", "ajouter_note", json!({ "texte": "Suite" }));
    let note = second_word(&note.await);
    let dit = c.refus(modifier(&note)).await;
    assert!(dit.contains("manifeste.modifie"), "{dit}");

    let m = json!({
        "backend": { "langage": "python" },
        "lit": [autre, note, "absent"], "modifie": [note],
    });
    c.0.ok("a1", "modifier_carte", json!({ "id": c.1, "manifeste": m }))
        .await;
    assert_eq!(c.faire(modifier(&note)).await, Value::Null);
    let lu = c.faire(lire(&note)).await;
    assert_eq!((&lu["texte"], &lu["x"]), (&json!("Suite"), &json!(40.0)));
    let lu = c.faire(lire(&autre)).await;
    assert_eq!(
        (&lu["sorte"], &lu["texte"], &lu["etat"]),
        (&json!("carte"), &json!("Mesures"), &json!({}))
    );
    assert_eq!(
        c.refus(lire("absent")).await,
        "Élément introuvable : « absent »."
    );
}

#[tokio::test]
async fn the_state_written_by_a_backend_has_the_limits_of_the_page() {
    let c = Carte::avec(json!({})).await;
    let ecrire = |cle: String, n: usize| json!({ "op": "etat.ecrire", "cle": cle, "valeur": "é".repeat(n / 2) });
    // Avec ses guillemets, la valeur fait 64 Kio.
    assert_eq!(c.faire(ecrire("é".repeat(200), 65_534)).await, Value::Null);
    let trop = c.refus(ecrire("a".into(), 65_536)).await;
    assert!(trop.contains("64 Kio"), "{trop}");
    for cle in [String::new(), "é".repeat(201)] {
        let dit = c.refus(ecrire(cle, 2)).await;
        assert!(dit.contains("de 1 à 200 caractères"), "{dit}");
    }
    // Trop d'opérations à la fois : les suivantes sont refusées, sauf sur le bus,
    // qui a sa propre limite.
    let rafale = json!({ "op": "etat.ecrire", "cle": "n", "valeur": 1 });
    let (_, v) = c.0.backend(&c.1, "rafale", rafale).await;
    assert!(v["donnees"].as_u64().unwrap() > 0, "{v}");
    let rafale = json!({ "op": "bus.historique", "sujet": "mesure" });
    let (_, v) = c.0.backend(&c.1, "rafale", rafale).await;
    assert_eq!(v["donnees"], 0);
}

#[tokio::test]
async fn a_backend_uses_the_bus_and_asks_an_agent() {
    let c = Carte::avec(json!({ "publie": ["mesure", "prix"], "ecoute": ["mesure"] })).await;
    let m = json!({ "backend": { "langage": "python" }, "ecoute": ["prix"] });
    c.0.carte_backend(REPONDEUR, m).await;
    for n in 1..=3 {
        c.faire(json!({ "op": "bus.emettre", "sujet": "mesure", "donnees": n }))
            .await;
    }
    let vus = c
        .faire(json!({ "op": "bus.historique", "sujet": "mesure", "nombre": 2 }))
        .await;
    let vus: Vec<_> = vus
        .as_array()
        .unwrap()
        .iter()
        .map(|v| &v["donnees"])
        .collect();
    assert_eq!(vus, [2, 3]);
    let appel = json!({ "op": "bus.appeler", "sujet": "prix", "donnees": { "n": 5 } });
    assert_eq!(c.faire(appel).await["donnees"], 15);

    let question = json!({ "op": "demander", "question": "Que mesurer ?", "agent": "a2" });
    assert_eq!(c.faire(question).await, Value::Null);
    let h = c.0.history().await["messages"].to_string();
    assert!(h.contains("[carte « Mesures »] Que mesurer ?"), "{h}");
    c.refus(json!({ "op": "demander", "question": " " })).await;
}

#[tokio::test]
async fn a_backend_waits_for_the_flow_it_starts() {
    let c = Carte::avec(json!({ "flux": ["Double", "Long"] })).await;
    c.0.flux(suite("Double", json!({}), vec![resultat("{{entree.n}}")]));
    let long = json!({ "code": "echo ici > parti; sleep 300 & wait" });
    let long =
        c.0.flux(suite("Long", json!({}), vec![etape("S", "script", long)]));
    let lancer = |nom: &str| json!({ "op": "flux.lancer", "nom": nom, "entree": { "n": 4 } });
    assert_eq!(c.faire(lancer("Double")).await, json!(4));
    c.refus(lancer("Autre")).await;
    // Arrêté par l'humain, il n'a rien rendu.
    let arreter = async {
        c.0.salle_fichier("parti").await;
        let (_, l) =
            c.0.flux_api("GET", &format!("flux/executions?flux={long}"), Value::Null)
                .await;
        let x = l[0]["id"].as_str().unwrap_or_else(|| panic!("{l}"));
        let route = format!("flux/executions/{x}/arreter");
        c.0.flux_api("POST", &route, json!({})).await;
    };
    let (dit, ()) = tokio::join!(c.refus(lancer("Long")), arreter);
    assert_eq!(dit, "Le flux a échoué.");
}
