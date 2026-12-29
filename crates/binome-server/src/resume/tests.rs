use super::*;
use binome_store::versions::{Auteur, Changement, Genre};
use serde_json::{Value, json};

const DEPUIS: &str = "2026-01-02T00:00:00Z";
const AVANT: &str = "2026-01-01T00:00:00Z";
const APRES: &str = "2026-01-03T00:00:00Z";

fn rien() -> Faits {
    Faits {
        depuis: lire(DEPUIS).unwrap(),
        masque: Default::default(),
        demandes: vec![],
        agents: vec![],
        finis: vec![],
        ecritures: vec![],
        montrees: vec![],
        recits: vec![],
        fiches: vec![],
        cartes: vec![],
        versions: vec![],
        copies: vec![],
    }
}

fn textes(l: &[Ligne]) -> Vec<&str> {
    l.iter().map(|l| l.texte.as_str()).collect()
}

fn agent(id: &str, nom: &str, etat: AgentState, pause: Option<Pause>) -> EtatAgent {
    EtatAgent {
        id: id.into(),
        nom: nom.into(),
        etat,
        pause,
    }
}

fn fini(id: &str, auteur: &str, genre: &str, erreur: bool) -> Fini {
    Fini {
        id: id.into(),
        auteur: auteur.into(),
        nom: auteur.to_uppercase(),
        genre: genre.into(),
        erreur,
        quand: APRES.into(),
    }
}

fn montree(id: &str, recette: &str, reste: Value) -> VersionMontree {
    let mut v = json!({
        "id": id, "quand": APRES, "recette": recette, "agent": "a", "nom": "Ada",
        "question": "SECRET ?",
    });
    v.as_object_mut()
        .unwrap()
        .extend(reste.as_object().unwrap().clone());
    serde_json::from_value(v).unwrap()
}

fn recit(id: &str, flux: &str, etat: &str, debut: &str, duree: Option<f64>) -> Recit {
    serde_json::from_value(json!({
        "id": id, "flux": flux, "nom": flux.to_uppercase(), "etat": etat, "debut": debut,
        "duree": duree, "origine": { "genre": "main" }, "etapes": {},
        "erreur": "SECRET",
    }))
    .unwrap()
}

fn version(id: i64, auteur: Auteur, fichiers: &[&str]) -> Version {
    let changement = |c: &&str| Changement {
        chemin: c.to_string(),
        genre: Genre::Modifie,
        plus: 10,
        moins: 2,
        garde: true,
    };
    Version {
        id,
        quand: APRES.into(),
        auteur,
        message: None,
        titre: "SECRET".into(),
        fichiers: fichiers.iter().map(changement).collect(),
    }
}

#[test]
fn nothing_happened() {
    let f = rien();
    assert!(attentes(&f).is_empty() && echecs(&f).is_empty());
    assert!(changements(&f, "moi", "Moi").is_empty());
    assert_eq!(stats(&f, &[]), Stats::default());
}

#[test]
fn requests_name_the_agent_and_never_the_command() {
    let mut f = rien();
    for (i, genre) in ApprovalKind::ALL
        .into_iter()
        .chain([ApprovalKind::ProjectOptions])
        .enumerate()
    {
        f.demandes.push(EnAttente {
            id: format!("r{i}"),
            message: format!("m{i}"),
            agent: "Ada".into(),
            genre,
        });
    }
    let l = attentes(&f);
    assert_eq!(
        l[0],
        Ligne {
            cle: "demande:r0".into(),
            texte: "Ada attend ton autorisation.".into(),
            quand: None,
            ou: Some(Lieu::Message("m0".into())),
        }
    );
    assert_eq!(
        serde_json::to_value(&l[0]).unwrap(),
        json!({ "cle": "demande:r0", "texte": "Ada attend ton autorisation.",
                "ou": { "t": "message", "id": "m0" } })
    );
    let distincts: BTreeSet<_> = l.iter().map(|l| &l.texte).collect();
    assert_eq!(distincts.len(), 12);
}

#[test]
fn only_the_last_version_shown_of_each_recipe_waits() {
    let avis = json!({ "avis": { "choix": "bon", "texte": "", "quand": APRES } });
    let recul =
        json!([{ "fichier": "SECRET", "tests": ["t"], "ecartes": [], "verifications": [] }]);
    let mut f = rien();
    f.montrees = vec![
        montree("v3", "site", json!({})),
        montree("v2", "site", json!({ "reculs": recul })),
        montree("v1", "jeu", avis.clone()),
        montree("v0", "jeu", json!({})),
    ];
    let l = attentes(&f);
    assert_eq!(textes(&l), ["Ada attend ton avis sur ce qu'il te montre."]);
    assert_eq!(l[0].cle, "avis:v3");
    assert_eq!(l[0].ou, Some(Lieu::Apercu("site".into())));

    let mut jugee = avis;
    jugee["reculs"] = recul;
    f.montrees = vec![montree("v5", "site", jugee.clone())];
    let l = attentes(&f);
    assert_eq!(
        textes(&l),
        ["Des tests ont disparu du travail de Ada : à accepter ou non."]
    );
    assert_eq!(l[0].cle, "reculs:v5");
    jugee["reculsVus"] = true.into();
    f.montrees = vec![montree("v5", "site", jugee)];
    assert!(attentes(&f).is_empty());
}

#[test]
fn a_flow_waits_for_an_answer_or_a_review() {
    let mut f = rien();
    let demande: crate::flux::execution::Demande = serde_json::from_value(json!({
        "etape": "n1", "titre": "SECRET", "genre": "saisie", "texte": "SECRET", "debut": APRES,
    }))
    .unwrap();
    let mut en_cours = recit("e1", "tri", "en-cours", AVANT, None);
    en_cours.demandes = vec![demande.clone()];
    let mut finie = recit("e2", "tri", "arretee", AVANT, Some(1.0));
    finie.demandes = vec![demande];
    f.recits = vec![en_cours, finie];
    for (id, a_valider) in [("f1", true), ("f2", false)] {
        f.fiches.push(Fiche {
            id: id.into(),
            flux: binome_flux::Flux {
                nom: format!("Flux {id}"),
                description: "SECRET".into(),
                noeuds: vec![],
                liens: vec![],
            },
            actif: true,
            auteur: None,
            auteur_nom: String::new(),
            a_valider,
        });
    }
    let l = attentes(&f);
    assert_eq!(
        textes(&l),
        [
            "Le flux « TRI » attend ta réponse.",
            "Le flux « Flux f1 » attend ta relecture."
        ]
    );
    assert_eq!(l[0].cle, format!("question:e1:n1:{APRES}"));
    assert_eq!(l[0].ou, Some(Lieu::Flux("tri".into())));
    assert_eq!(l[1].ou, Some(Lieu::Flux("f1".into())));
}

#[test]
fn agents_wait_for_an_account_or_a_budget() {
    let mut f = rien();
    f.agents = vec![
        agent("a", "Ada", AgentState::NeedsAuth, None),
        agent("b", "Bob", AgentState::Idle, Some(Pause::Budget)),
        agent("c", "Cid", AgentState::Idle, Some(Pause::Economy)),
        agent("d", "Dan", AgentState::Idle, Some(Pause::Human)),
        agent("e", "Eve", AgentState::Error, None),
    ];
    assert_eq!(
        textes(&attentes(&f)),
        [
            "Ada a besoin que tu te connectes à son compte.",
            "Bob est en pause : son budget est atteint.",
            "Cid est en pause : son abonnement approche de sa limite.",
        ]
    );
    let l = echecs(&f);
    assert_eq!(
        textes(&l),
        ["Eve ne peut pas travailler : voir son erreur."]
    );
    // Son message en erreur le dit déjà.
    f.finis = vec![fini("m1", "e", "agent", true)];
    assert_eq!(textes(&echecs(&f)), ["E s'est arrêté sur une erreur."]);
}

#[test]
fn cards_wait_for_the_network_or_are_broken() {
    let mut f = rien();
    let carte = |id: &str, reseau, erreurs| CarteVue {
        id: id.into(),
        titre: format!(" Carte\n{id} "),
        reseau,
        erreurs,
    };
    f.cartes = vec![
        carte("x", true, 0),
        carte("y", false, 1),
        carte("z", false, 2),
    ];
    let l = attentes(&f);
    assert_eq!(textes(&l), ["La carte « Carte x » demande le réseau."]);
    assert_eq!(l[0].ou, Some(Lieu::Carte("x".into())));
    assert_eq!(
        textes(&echecs(&f)),
        [
            "La carte « Carte y » a 1 erreur.",
            "La carte « Carte z » a 2 erreurs."
        ]
    );
}

#[test]
fn a_copy_with_changes_waits_to_be_taken() {
    let mut f = rien();
    let copie = |id: &str, fichiers: &[&str]| Copie {
        id: id.into(),
        nom: "Ada".into(),
        quand: APRES.into(),
        fichiers: version(1, Auteur::dehors(), fichiers).fichiers,
        retard: 0,
        sceau: "s".into(),
        probleme: None,
    };
    f.copies = vec![copie("a", &["x", "y"]), copie("b", &[])];
    let l = attentes(&f);
    assert_eq!(
        textes(&l),
        ["Le travail de Ada attend d'être repris (2 fichiers)."]
    );
    assert_eq!(l[0].cle, "copie:a:s");
}

#[test]
fn messages_are_counted_by_agent() {
    let mut f = rien();
    f.finis = vec![
        fini("m1", "ada", "agent", false),
        fini("m2", "ada", "agent", true),
        fini("m3", "bob", "agent", false),
        fini("m4", "ada", "agent", false),
        fini("m5", "ada", "agent", true),
        fini("m6", "léa", "human", false),
        fini("m7", "binome", "system", true),
    ];
    let l = changements(&f, "", "");
    assert_eq!(textes(&l), ["ADA a répondu 2 fois.", "BOB a répondu."]);
    assert_eq!(
        (l[0].cle.as_str(), &l[0].ou),
        ("reponse:m4", &Some(Lieu::Message("m4".into())))
    );
    let l = echecs(&f);
    assert_eq!(textes(&l), ["ADA s'est arrêté 2 fois sur une erreur."]);
    assert_eq!(l[0].cle, "erreur:m5");
    let s = stats(&f, &[]);
    assert_eq!((s.reponses, s.messages), (5, 1));
}

#[test]
fn flows_count_when_they_end_and_tries_do_not() {
    let mut f = rien();
    let mut essai = recit("e7", "essai", "echouee", APRES, Some(1.0));
    essai.origine.genre = "essai".into();
    let mut fille = recit("e8", "fille", "echouee", APRES, Some(1.0));
    fille.parent = Some("e1".into());
    f.recits = vec![
        recit("e1", "tri", "echouee", APRES, Some(1.0)),
        // Commencé avant, fini après.
        recit("e2", "tri", "interrompue", AVANT, Some(86_401.0)),
        recit("e3", "tri", "echouee", AVANT, Some(86_400.0)),
        recit("e4", "envoi", "reussie", APRES, Some(1.0)),
        recit("e5", "envoi", "refusee", APRES, None),
        recit("e6", "envoi", "arretee", APRES, Some(1.0)),
        essai,
        fille,
        recit("e9", "date", "echouee", "hier", Some(1.0)),
        recit("e10", "loin", "echouee", APRES, Some(1e300)),
        recit("e11", "vieux", "echouee", AVANT, None),
    ];
    let l = echecs(&f);
    assert_eq!(
        textes(&l),
        [
            "Le flux « TRI » a échoué 2 fois.",
            "Le flux « LOIN » a échoué."
        ]
    );
    assert_eq!(l[0].cle, "flux:e1");
    assert_eq!(
        textes(&changements(&f, "", "")),
        ["Le flux « ENVOI » a tourné 2 fois."]
    );
    assert_eq!(stats(&f, &[]).flux, 5);
}

#[test]
fn failed_tests_count_when_they_end() {
    let teste = |quand: &str, etat: &str, duree: f64, avis: Option<&str>| {
        let avis = avis.map(|q| json!({ "choix": "bon", "texte": "", "quand": q }));
        let mut f = rien();
        f.montrees = vec![montree(
            "v1",
            "site",
            json!({ "quand": quand, "avis": avis, "tests": { "etat": etat, "duree": duree, "resume": "SECRET" } }),
        )];
        echecs(&f)
    };
    let l = teste(APRES, "echoues", 1.0, None);
    assert_eq!(textes(&l), ["Les tests du travail de Ada ont échoué."]);
    assert_eq!(l[0].cle, "tests:v1");
    assert!(teste(APRES, "reussis", 1.0, None).is_empty());
    assert!(teste(AVANT, "echoues", 86_400.0, None).is_empty());
    assert_eq!(teste(AVANT, "echoues", 86_401.0, None).len(), 1);
    assert_eq!(teste(AVANT, "echoues", 1.0, Some(APRES)).len(), 1);
    assert!(teste(AVANT, "echoues", 1.0, Some(AVANT)).is_empty());
}

#[test]
fn code_is_told_by_author_without_me() {
    let mut f = rien();
    let ada = || Auteur::agent("a", "Ada");
    f.versions = vec![
        version(9, ada(), &["x", "y"]),
        version(8, Auteur::humain("Léa"), &["x"]),
        version(7, Auteur::humain("Moi"), &["x"]),
        version(6, ada(), &["x"]),
        version(5, Auteur::plusieurs_agents(), &["z"]),
        version(4, Auteur::dehors(), &["z"]),
    ];
    let l = changements(&f, "", "Moi");
    assert_eq!(
        textes(&l),
        [
            "Ada a changé 2 fichiers du code (+30 −6).",
            "Léa a changé 1 fichier du code (+10 −2).",
            "Plusieurs agents ont changé 1 fichier du code (+10 −2).",
            "1 fichier du code changé hors de Binome (+10 −2).",
        ]
    );
    assert_eq!(l[0].ou, Some(Lieu::Code("9".into())));
    let s = stats(&f, &[]);
    assert_eq!((s.versions, s.fichiers, s.plus, s.moins), (6, 3, 70, 14));
}

#[test]
fn the_canvas_is_told_without_me_nor_binome() {
    let mut f = rien();
    let e = |auteur: &str, genre: &str, nombre| Ecritures {
        auteur: auteur.into(),
        nom: auteur.to_uppercase(),
        genre: genre.into(),
        nombre,
    };
    f.ecritures = vec![
        e("ada", "agent", 3),
        e("moi", "human", 9),
        e("binome", "system", 5),
        e("léa", "human", 1),
        e("bob", "human", 1),
    ];
    let l = changements(&f, "moi", "BOB");
    assert_eq!(
        textes(&l),
        [
            "ADA a changé le canevas (3 gestes).",
            "LÉA a changé le canevas (1 geste)."
        ]
    );
    assert_eq!(l[0].cle, "canevas:ada");
}

#[test]
fn names_stay_short_on_one_line() {
    assert_eq!(nom("  a\n b "), "a b");
    assert_eq!(nom(" \n"), "sans nom");
    assert_eq!(nom(&"é".repeat(MAX_NOM)), "é".repeat(MAX_NOM));
    assert_eq!(
        nom(&"é".repeat(MAX_NOM + 1)),
        format!("{}…", "é".repeat(MAX_NOM))
    );
}

#[test]
fn a_date_counts_only_after() {
    let d = lire(DEPUIS).unwrap();
    assert!(apres(APRES, d) && !apres(DEPUIS, d) && !apres(AVANT, d) && !apres("?", d));
}

#[test]
fn a_secret_is_hidden_before_its_name_is_cut() {
    let mut f = rien();
    let secret = "jeton-tres-secret".to_string();
    f.masque = Arc::new(Masque::new(vec![("CLE".into(), secret.clone())]));
    // Coupé d'abord, le nom garderait le début du secret, que rien ne masquerait.
    let long = format!("{}{secret}", "a".repeat(MAX_NOM - 10));
    f.agents = vec![
        agent("a", &long, AgentState::NeedsAuth, None),
        agent("b", &secret, AgentState::NeedsAuth, None),
    ];
    let lignes = attentes(&f);
    let lus = textes(&lignes);
    assert!(
        !lus[0].contains("jeton") && lus[0].contains("[secret CL…"),
        "{lus:?}"
    );
    assert!(lus[1].starts_with("[secret CLE] a besoin"), "{lus:?}");
}
