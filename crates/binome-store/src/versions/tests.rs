use super::*;

fn ouvrir() -> (tempfile::TempDir, Historique) {
    let d = tempfile::tempdir().unwrap();
    let h = Historique::ouvrir(&d.path().join("versions")).unwrap();
    (d, h)
}

/// Garde `texte` et rend son empreinte.
fn garder(h: &Historique, texte: &str) -> String {
    let e = empreinte(texte.as_bytes());
    h.garder(&e, texte.as_bytes()).unwrap();
    e
}

fn trace(h: &Historique, chemin: &str, avant: Option<&str>, apres: Option<&str>) -> Trace {
    Trace {
        chemin: chemin.into(),
        avant: avant.map(|t| garder(h, t)),
        apres: apres.map(|t| garder(h, t)),
        plus: 2,
        moins: 1,
    }
}

fn ajouter(h: &Historique, auteur: &Auteur, message: Option<&str>, traces: &[Trace]) -> i64 {
    h.ajouter(&Nouvelle {
        quand: "2026-12-25T10:00:00Z",
        auteur,
        message,
        titre: "Titre",
        travail: "/projet",
        simple: false,
        traces,
    })
    .unwrap()
}

/// Un texte que la compression ne réduit pas : `n` octets environ.
fn bruit(graine: u32, n: usize) -> Vec<u8> {
    let mut x = graine.wrapping_mul(2_654_435_761).max(1);
    (0..n)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            x as u8
        })
        .collect()
}

#[test]
fn a_content_is_kept_once_compressed_and_checked() {
    let (d, h) = ouvrir();
    let texte = "ligne\n".repeat(1000);
    let e = empreinte(texte.as_bytes());
    assert_eq!(e.len(), 64);
    assert_eq!(
        empreinte(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert!(!h.garde(&e).unwrap());
    assert_eq!(h.contenu(&e).unwrap(), None);
    let place = h.garder(&e, texte.as_bytes()).unwrap();
    assert!(place > 0 && place < 200, "{place}");
    assert_eq!(h.garder(&e, texte.as_bytes()).unwrap(), 0, "déjà là");
    assert_eq!(h.place().unwrap(), place);
    assert!(h.garde(&e).unwrap());
    assert_eq!(h.contenu(&e).unwrap().unwrap(), texte.as_bytes());
    // Rangé par empreinte ; abîmé, il ne se rend pas.
    let objet = d.path().join("versions/objets").join(&e[..2]).join(&e[2..]);
    assert_eq!(fs::metadata(&objet).unwrap().len(), place);
    fs::write(&objet, b"casse").unwrap();
    assert_eq!(h.contenu(&e).unwrap(), None);
    // Un autre contenu, bien compressé, n'est pas le bon non plus.
    let autre = garder(&h, "autre");
    let autre = d
        .path()
        .join("versions/objets")
        .join(&autre[..2])
        .join(&autre[2..]);
    fs::copy(autre, &objet).unwrap();
    assert_eq!(h.contenu(&e).unwrap(), None);
    fs::remove_file(&objet).unwrap();
    assert_eq!(h.contenu(&e).unwrap(), None);
}

#[test]
fn a_folder_is_new_once_and_another_one_takes_its_place() {
    let (_d, h) = ouvrir();
    let c = |e: &str| Connu {
        taille: 3,
        date: -7,
        empreinte: e.into(),
    };
    assert!(h.poser_racine("", "/a").unwrap());
    assert!(!h.poser_racine("", "/a").unwrap());
    assert!(h.poser_racine("/dossiers/Docs/", "/docs").unwrap());
    h.retenir("x.rs", &c("1")).unwrap();
    h.retenir("/dossiers/Docs/y.md", &c("2")).unwrap();
    assert_eq!(h.connu("x.rs").unwrap(), Some(c("1")));
    assert_eq!(h.connu("z").unwrap(), None);
    let cles = |p: &str| h.connus(p).unwrap().into_keys().collect::<Vec<_>>();
    assert_eq!(cles(""), ["x.rs"]);
    assert_eq!(cles("/dossiers/Docs/"), ["/dossiers/Docs/y.md"]);
    assert_eq!(h.racines().unwrap(), ["", "/dossiers/Docs/"]);
    // Un autre dossier de travail : ce qu'on savait de l'ancien s'oublie.
    assert!(h.poser_racine("", "/b").unwrap());
    assert!(cles("").is_empty());
    assert_eq!(cles("/dossiers/Docs/").len(), 1);
    h.oublier_racine("/dossiers/Docs/").unwrap();
    assert_eq!(h.racines().unwrap(), [""]);
    assert!(cles("/dossiers/Docs/").is_empty());
}

#[test]
fn a_batch_is_all_or_nothing() {
    let (_d, h) = ouvrir();
    let c = Connu {
        taille: 1,
        date: 1,
        empreinte: "e".into(),
    };
    let rate: Result<(), crate::StoreError> = h.lot(|| {
        h.retenir("a", &c)?;
        Err(crate::StoreError::NotFound("x".into()))
    });
    assert!(rate.is_err());
    assert_eq!(h.connu("a").unwrap(), None);
    h.lot(|| h.retenir("a", &c)).unwrap();
    assert!(h.connu("a").unwrap().is_some());
}

#[test]
fn versions_come_newest_first_with_their_files() {
    let (_d, h) = ouvrir();
    let a = Auteur::agent("a1", "Assistant");
    let traces = [
        trace(&h, "b.rs", Some("un"), Some("deux")),
        trace(&h, "a.rs", None, Some("neuf")),
        trace(&h, "c.rs", Some("vieux"), None),
    ];
    let v1 = ajouter(&h, &a, Some("m1"), &traces);
    let jamais = Trace {
        avant: Some("t9".into()),
        ..trace(&h, "a.rs", None, Some("x"))
    };
    let v2 = ajouter(&h, &Auteur::humain("Maître"), None, &[jamais]);
    let v3 = ajouter(
        &h,
        &Auteur::dehors(),
        None,
        &[trace(&h, "d", None, Some("d"))],
    );

    let v = h.version(v1).unwrap().unwrap();
    assert_eq!(
        serde_json::to_value(&v).unwrap(),
        serde_json::json!({
            "id": v1, "quand": "2026-12-25T10:00:00Z",
            "auteur": { "sorte": "agent", "id": "a1", "nom": "Assistant" },
            "message": "m1", "titre": "Titre",
            "fichiers": [
                { "chemin": "a.rs", "genre": "cree", "plus": 2, "moins": 1, "garde": true },
                { "chemin": "b.rs", "genre": "modifie", "plus": 2, "moins": 1, "garde": true },
                { "chemin": "c.rs", "genre": "supprime", "plus": 2, "moins": 1, "garde": true },
            ]
        })
    );
    let v = h.version(v2).unwrap().unwrap();
    assert_eq!(v.auteur, Auteur::humain("Maître"));
    assert!(!v.fichiers[0].garde, "l'avant n'est pas gardé");
    assert_eq!(h.version(v3).unwrap().unwrap().auteur, Auteur::dehors());
    assert_eq!(h.version(99).unwrap(), None);

    let ids = |c: Option<&str>, avant: Option<i64>, n: usize| -> Vec<i64> {
        h.versions(c, avant, n)
            .unwrap()
            .iter()
            .map(|v| v.id)
            .collect()
    };
    assert_eq!(ids(None, None, 50), [v3, v2, v1]);
    assert_eq!(ids(None, None, 2), [v3, v2]);
    assert_eq!(ids(None, None, 0), [v3], "une au moins");
    assert_eq!(ids(None, Some(v3), 50), [v2, v1]);
    assert_eq!(ids(Some("a.rs"), None, 50), [v2, v1]);
    assert_eq!(ids(Some("a.rs"), Some(v2), 50), [v1]);
    assert_eq!(h.versions(None, None, 1).unwrap()[0].fichiers.len(), 1);

    assert_eq!(h.du_message("m1").unwrap(), [v1]);
    assert!(h.du_message("m2").unwrap().is_empty());
    assert_eq!(h.origine(v1).unwrap(), Some(("/projet".into(), false)));
    assert_eq!(h.origine(99).unwrap(), None);
    assert_eq!(h.traces(v1).unwrap()[1], traces[0]);
}

#[test]
fn a_save_joins_the_previous_one_or_cancels_it() {
    let (_d, h) = ouvrir();
    let v = ajouter(
        &h,
        &Auteur::humain("M"),
        None,
        &[trace(&h, "a", Some("1"), Some("2"))],
    );
    let suite = trace(&h, "a", Some("1"), Some("3"));
    h.rejoindre(v, "2026-12-25T10:01:00Z", Some(&suite))
        .unwrap();
    assert_eq!(h.version(v).unwrap().unwrap().quand, "2026-12-25T10:01:00Z");
    assert_eq!(h.traces(v).unwrap(), [suite]);
    h.rejoindre(v, "", None).unwrap();
    assert_eq!(h.version(v).unwrap(), None);
    assert!(h.traces(v).unwrap().is_empty());
}

/// Une version d'un fichier de `n` octets qui remplace le précédent.
fn gros(h: &Historique, i: u32, n: usize) -> i64 {
    let octets = [bruit(i, n), bruit(i + 1, n)];
    let [avant, apres] = octets.map(|o| {
        let e = empreinte(&o);
        h.garder(&e, &o).unwrap();
        e
    });
    let t = Trace {
        chemin: "f".into(),
        avant: Some(avant),
        apres: Some(apres.clone()),
        plus: 0,
        moins: 0,
    };
    h.retenir(
        "f",
        &Connu {
            taille: n as u64,
            date: 1,
            empreinte: apres,
        },
    )
    .unwrap();
    ajouter(h, &Auteur::dehors(), None, &[t])
}

#[test]
fn the_oldest_versions_leave_first() {
    let (d, h) = ouvrir();
    let ids: Vec<i64> = (1..=4).map(|i| gros(&h, i, 1000)).collect();
    let tout = h.place().unwrap();
    // La marge couvre l'enrobage de chaque compresseur (miniz, zlib-rs).
    assert!((5000..5500).contains(&tout), "cinq contenus : {tout}");
    h.purger(tout).unwrap();
    assert_eq!(h.versions(None, None, 9).unwrap().len(), 4, "tout tient");
    h.purger(tout - 1).unwrap();
    let restent: Vec<i64> = h
        .versions(None, None, 9)
        .unwrap()
        .iter()
        .map(|v| v.id)
        .collect();
    assert_eq!(restent, [ids[3], ids[2], ids[1]]);
    assert!(
        h.versions(None, None, 9)
            .unwrap()
            .iter()
            .all(|v| v.fichiers[0].garde)
    );
    // Les fichiers sont partis aussi, pas ceux qui servent.
    let objets = |h: &Historique| {
        let mut n = 0;
        for d in fs::read_dir(d.path().join("versions/objets")).unwrap() {
            n += fs::read_dir(d.unwrap().path()).unwrap().count();
        }
        assert_eq!(
            h.empreintes("SELECT empreinte FROM objets").unwrap().len(),
            n
        );
        n
    };
    assert_eq!(objets(&h), 4);
    // Il ne reste que la mesure, qui n'a droit qu'à la moitié.
    h.purger(1500).unwrap();
    assert!(h.versions(None, None, 9).unwrap().is_empty());
    assert_eq!(objets(&h), 1);
    h.purger(900).unwrap();
    assert_eq!(objets(&h), 0);
    assert!(h.connu("f").unwrap().is_some(), "la mesure reste");
}

#[test]
fn the_biggest_files_of_the_measure_leave_before_any_version() {
    let (_d, h) = ouvrir();
    let v = gros(&h, 1, 1000);
    for (i, n) in [(10, 3000), (11, 500), (12, 2000)] {
        let o = bruit(i, n);
        let e = empreinte(&o);
        h.garder(&e, &o).unwrap();
        let c = Connu {
            taille: n as u64,
            date: 1,
            empreinte: e,
        };
        h.retenir(&format!("m{i}"), &c).unwrap();
    }
    // 2000 de version, 5500 de mesure ; la mesure revient sous 3000.
    h.purger(6000).unwrap();
    let garde = |c: &str| h.garde(&h.connu(c).unwrap().unwrap().empreinte).unwrap();
    assert!(!garde("m10"));
    assert!(garde("m11") && garde("m12"));
    assert!(h.version(v).unwrap().unwrap().fichiers[0].garde);
}

/// Un fichier mesuré, sans version. Rend la place qu'il prend.
fn mesure(h: &Historique, chemin: &str, octets: &[u8]) -> u64 {
    let empreinte = empreinte(octets);
    let place = h.garder(&empreinte, octets).unwrap();
    let c = Connu {
        taille: octets.len() as u64,
        date: 1,
        empreinte,
    };
    h.retenir(chemin, &c).unwrap();
    place
}

#[test]
fn the_measure_gives_back_just_enough() {
    let (_d, h) = ouvrir();
    mesure(&h, "grand", &bruit(1, 2000));
    let petit = mesure(&h, "petit", &bruit(2, 1000));
    // Il faut rendre exactement la place du plus grand : l'autre reste.
    h.purger(2 * petit).unwrap();
    assert_eq!(h.place().unwrap(), petit);
}

#[test]
fn as_many_files_of_the_measure_leave_as_needed() {
    let (_d, h) = ouvrir();
    for (i, n) in [(1, 3000), (2, 2500), (3, 500)] {
        mesure(&h, &format!("m{i}"), &bruit(i, n));
    }
    h.purger(2000).unwrap();
    let place = h.place().unwrap();
    assert!(
        (500..1000).contains(&place),
        "le plus petit reste : {place}"
    );
}

#[test]
fn a_measure_within_its_half_stays_whole() {
    let (_d, h) = ouvrir();
    let place = mesure(&h, "m", &bruit(9, 1000));
    let version = |i: u32| {
        let o = String::from_utf8_lossy(&bruit(i, 900)).into_owned();
        ajouter(
            &h,
            &Auteur::dehors(),
            None,
            &[trace(&h, "v", None, Some(&o))],
        );
    };
    version(1);
    version(2);
    // Juste la moitié : ce sont les versions qui partent.
    h.purger(2 * place).unwrap();
    assert!(h.garde(&empreinte(&bruit(9, 1000))).unwrap());
    assert!(h.place().unwrap() <= 2 * place);
    version(3);
    version(4);
    h.purger(2 * place + 100).unwrap();
    assert!(h.garde(&empreinte(&bruit(9, 1000))).unwrap());
}

#[test]
fn a_content_nothing_uses_leaves_and_zero_keeps_nothing() {
    let (_d, h) = ouvrir();
    garder(&h, "perdu");
    gros(&h, 1, 100);
    h.poser_racine("", "/a").unwrap();
    h.purger(1_000_000).unwrap();
    assert!(!h.garde(&empreinte(b"perdu")).unwrap());
    assert_eq!(h.versions(None, None, 9).unwrap().len(), 1);
    h.purger(0).unwrap();
    assert!(h.versions(None, None, 9).unwrap().is_empty());
    assert_eq!(h.place().unwrap(), 0);
    assert_eq!(h.connu("f").unwrap(), None);
    assert!(h.racines().unwrap().is_empty());
}

fn note(chemin: &str, genre: Genre, dehors: bool) -> Note {
    Note {
        chemin: chemin.into(),
        genre,
        dehors,
    }
}

#[test]
fn an_agent_learns_what_changed_since_its_last_turn() {
    let (_d, h) = ouvrir();
    h.noter(&note("vieux", Genre::Modifie, false)).unwrap();
    assert!(h.relire_nouveautes("a1").unwrap().is_empty());
    assert!(h.nouveautes("a1").unwrap().is_empty(), "premier tour");
    for n in [
        note("b", Genre::Cree, false),
        note("a", Genre::Modifie, true),
        note("b", Genre::Modifie, false),
        note("c", Genre::Modifie, false),
        note("c", Genre::Supprime, true),
    ] {
        h.noter(&n).unwrap();
    }
    let attendu = [
        note("a", Genre::Modifie, true),
        note("b", Genre::Cree, false),
        note("c", Genre::Supprime, true),
    ];
    assert_eq!(h.nouveautes("a1").unwrap(), attendu);
    assert_eq!(
        h.relire_nouveautes("a1").unwrap(),
        attendu,
        "relu en cours de tour"
    );
    h.noter(&note("d", Genre::Cree, false)).unwrap();
    assert_eq!(h.relire_nouveautes("a1").unwrap().len(), 4);
    assert_eq!(h.nouveautes("a1").unwrap(), [note("d", Genre::Cree, false)]);
    assert!(h.nouveautes("a1").unwrap().is_empty());
    assert!(h.nouveautes("a2").unwrap().is_empty(), "chacun le sien");
}

#[test]
fn old_notes_are_dropped() {
    let (_d, h) = ouvrir();
    h.nouveautes("a").unwrap();
    h.lot(|| -> Result<()> {
        for i in 0..=MAX_NOTES {
            h.noter(&note(&i.to_string(), Genre::Modifie, false))?;
        }
        Ok(())
    })
    .unwrap();
    let restent = h.nouveautes("a").unwrap();
    assert_eq!(restent.len() as i64, MAX_NOTES);
    assert!(!restent.iter().any(|n| n.chemin == "0"));
}

#[test]
fn a_proposal_keeps_its_state_and_loses_its_texts() {
    let (_d, h) = ouvrir();
    let p = Proposition {
        id: 0,
        chemin: "a.rs".into(),
        commentaire: "Plus clair".into(),
        agent: "a1".into(),
        etat: EtatProposition::Attente,
        reponse: None,
        quand: "2026-12-25T10:00:00Z".into(),
        plus: 1,
        moins: 2,
        nom: "Maître".into(),
        base: Some("avant".into()),
        texte: "après".into(),
    };
    let id = h.proposer(&p).unwrap();
    let lue = h.proposition(id).unwrap().unwrap();
    assert_eq!(lue, Proposition { id, ..p.clone() });
    assert_eq!(
        serde_json::to_value(&lue).unwrap(),
        serde_json::json!({
            "id": id, "chemin": "a.rs", "commentaire": "Plus clair", "agent": "a1",
            "etat": "attente", "reponse": null, "quand": "2026-12-25T10:00:00Z",
            "plus": 1, "moins": 2
        })
    );
    let deux = h.proposer(&Proposition { base: None, ..p }).unwrap();
    for (etat, mot) in [
        (EtatProposition::Appliquee, "appliquee"),
        (EtatProposition::Refusee, "refusee"),
        (EtatProposition::Retiree, "retiree"),
    ] {
        h.repondre(id, etat, Some("non")).unwrap();
        let lue = h.proposition(id).unwrap().unwrap();
        assert_eq!(serde_json::to_value(lue.etat).unwrap(), mot);
        assert_eq!(
            (lue.reponse.as_deref(), lue.base, lue.texte),
            (Some("non"), None, String::new())
        );
    }
    let ids: Vec<i64> = h.propositions().unwrap().iter().map(|p| p.id).collect();
    assert_eq!(ids, [deux, id]);
    assert_eq!(h.propositions().unwrap()[0].texte, "après");
    h.effacer_proposition(id).unwrap();
    assert_eq!(h.proposition(id).unwrap(), None);
    // Les plus vieilles réponses partent ; une proposition en attente reste.
    h.lot(|| -> Result<()> {
        for _ in 0..=MAX_REPONDUES {
            let id = h.proposer(&Proposition {
                texte: "x".into(),
                ..lue.clone()
            })?;
            h.repondre(id, EtatProposition::Refusee, None)?;
        }
        Ok(())
    })
    .unwrap();
    assert_eq!(h.propositions().unwrap().len() as i64, MAX_REPONDUES + 1);
    assert!(h.proposition(deux).unwrap().is_some());
}

#[test]
fn everything_is_there_after_a_restart() {
    let d = tempfile::tempdir().unwrap();
    let store = Store::open(d.path()).unwrap();
    let id = store.create_project("P").unwrap().id;
    let dossier = store.dossier_versions(&id).unwrap();
    assert_eq!(dossier, d.path().join(&id).join("versions"));
    assert!(!dossier.exists());
    let v = {
        let h = Historique::ouvrir(&dossier).unwrap();
        ajouter(
            &h,
            &Auteur::plusieurs_agents(),
            None,
            &[trace(&h, "a", None, Some("x"))],
        )
    };
    let h = Historique::ouvrir(&dossier).unwrap();
    let lue = h.version(v).unwrap().unwrap();
    assert_eq!(lue.auteur, Auteur::plusieurs_agents());
    assert_eq!(lue.auteur.nom, "Plusieurs agents");
    assert_eq!(h.contenu(&empreinte(b"x")).unwrap().unwrap(), b"x");
    assert!(store.dossier_versions("../x").is_err());
    let apercus = store.dossier_apercus(&id).unwrap();
    assert_eq!(apercus, d.path().join(&id).join("conversions"));
    assert!(store.dossier_apercus("../x").is_err());
}

#[test]
fn a_content_is_five_mebibytes_at_most() {
    assert_eq!(MAX_OBJET, 5_242_880);
}

#[test]
fn forgetting_the_versions_keeps_the_last_measure() {
    let (_d, h) = ouvrir();
    assert_eq!(
        (h.nombre().unwrap(), h.place_des_versions().unwrap()),
        (0, 0)
    );
    let t = trace(&h, "a.txt", Some("un"), Some("deux"));
    let connu = Connu {
        taille: 4,
        date: 1,
        empreinte: t.apres.clone().unwrap(),
    };
    h.retenir("a.txt", &connu).unwrap();
    ajouter(&h, &Auteur::humain("Léa"), None, std::slice::from_ref(&t));
    let toute = h.place().unwrap();
    let rendue = h.place_des_versions().unwrap();
    assert_eq!(h.nombre().unwrap(), 1);
    assert!(rendue > 0 && rendue < toute, "{rendue} sur {toute}");
    h.oublier_versions().unwrap();
    assert_eq!(h.versions(None, None, 10).unwrap(), []);
    assert_eq!(h.place().unwrap(), toute - rendue);
    assert_eq!(
        (h.nombre().unwrap(), h.place_des_versions().unwrap()),
        (0, 0)
    );
    assert_eq!(h.contenu(&t.avant.unwrap()).unwrap(), None);
    assert_eq!(h.contenu(&connu.empreinte).unwrap().unwrap(), b"deux");
    assert_eq!(h.connu("a.txt").unwrap(), Some(connu));
}
