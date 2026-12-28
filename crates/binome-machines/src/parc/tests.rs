use super::*;
use crate::demande::{Besoins, Maximum, Reseau, Vie};

fn machine(coeurs: u32, memoire_mo: u64) -> Machine {
    Machine {
        coeurs: Coeurs::milliemes(coeurs * 1000),
        memoire_mo,
        gpu: false,
        allumee: true,
        plafonds: BTreeMap::new(),
        projets: None,
    }
}

/// Un serveur (4 cœurs, 4000 Mo) et un PC (8 cœurs, 8000 Mo, carte graphique).
fn parc() -> Parc {
    let mut p = Parc::default();
    p.regler_machine(SERVEUR, machine(4, 4000)).unwrap();
    let pc = Machine {
        gpu: true,
        ..machine(8, 8000)
    };
    p.regler_machine("pc", pc).unwrap();
    p
}

fn demande(ou: &str, coeurs: u32, memoire_mo: u64) -> Demande {
    Demande {
        projet: "p".into(),
        agent: None,
        genre: Genre::Fil,
        image: "i".into(),
        commande: vec![],
        machine: ou.to_string().try_into().unwrap(),
        besoins: Some(Besoins {
            coeurs: Coeurs::milliemes(coeurs * 1000),
            memoire_mo,
            gpu: false,
        }),
        maximum: Maximum::default(),
        reseau: Reseau::Aucun,
        vie: Vie::Tour,
    }
}

fn agent(ou: &str, nom: &str) -> Demande {
    Demande {
        agent: Some(nom.into()),
        ..demande(ou, 1, 1000)
    }
}

fn place(m: &str) -> Result<Reponse, String> {
    Ok(Reponse::Place(m.into()))
}

fn attente(r: Result<Reponse, String>) -> String {
    match r {
        Ok(Reponse::Attente(raison)) => raison,
        autre => panic!("{autre:?}"),
    }
}

fn servis(noms: &[(&str, &str)]) -> Vec<(String, String)> {
    noms.iter()
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .collect()
}

#[test]
fn auto_prend_le_serveur_puis_la_machine_la_plus_libre() {
    let mut p = parc();
    p.regler_machine("atelier", machine(8, 9000)).unwrap();
    assert_eq!(p.demander("a", demande("auto", 4, 4000)), place(SERVEUR));
    assert_eq!(p.demander("b", demande("auto", 1, 2000)), place("atelier"));
    // Il reste 7000 Mo à l'atelier, 8000 au PC.
    assert_eq!(p.demander("c", demande("auto", 1, 1000)), place("pc"));
    // 7000 des deux côtés : la première par son nom.
    assert_eq!(p.demander("d", demande("auto", 1, 1000)), place("atelier"));
    assert_eq!(p.machine_de("a"), Some(SERVEUR));
    assert_eq!(p.machine_de("z"), None);
    assert_eq!(p.pris("atelier"), (Coeurs::milliemes(2000), 3000));
    let noms: Vec<_> = p.machines().map(|(n, _)| n).collect();
    assert_eq!(noms, ["atelier", "pc", SERVEUR]);
}

#[test]
fn preferer_une_machine_va_ailleurs_si_elle_ne_peut_pas() {
    let mut p = parc();
    assert_eq!(p.demander("a", demande("prefere:pc", 8, 1000)), place("pc"));
    let b = p.demander("b", demande("prefere:pc", 1, 1000));
    assert_eq!(b, place(SERVEUR));
    let c = p.demander("c", demande("prefere:perdue", 1, 1000));
    assert_eq!(c, place(SERVEUR));
}

#[test]
fn seulement_attend_la_machine_eteinte() {
    let mut p = parc();
    assert_eq!(p.eteindre("pc"), Ok(vec![]));
    let raison = attente(p.demander("a", demande("seulement:pc", 1, 1000)));
    assert_eq!(raison, "« pc » est éteinte");
    assert_eq!(p.en_attente(), servis(&[("a", "« pc » est éteinte")]));
    let retour = p.regler_machine("pc", machine(8, 8000)).unwrap();
    assert_eq!(retour, servis(&[("a", "pc")]));
    assert_eq!(p.en_attente(), vec![]);
}

#[test]
fn ce_qui_n_entrera_jamais_est_refuse_avec_la_raison() {
    let mut p = parc();
    let refus = |p: &mut Parc, d| p.demander("a", d).unwrap_err();
    assert_eq!(
        refus(&mut p, demande("auto", 9, 1000)),
        "« pc » offre 8 cœurs et 8000 Mo, il en faut 9 et 1000 ; \
         « serveur » offre 4 cœurs et 4000 Mo, il en faut 9 et 1000"
    );
    assert!(refus(&mut p, demande("auto", 1, 8001)).contains("8001"));
    let mut graphique = demande("seulement:serveur", 1, 1000);
    graphique.besoins.as_mut().unwrap().gpu = true;
    let r = refus(&mut p, graphique.clone());
    assert_eq!(r, "« serveur » n'a pas de carte graphique");
    graphique.machine = Choix::Auto;
    assert_eq!(p.demander("g", graphique), place("pc"));
    let r = refus(&mut p, demande("seulement:perdue", 1, 1000));
    assert_eq!(r, "machine inconnue : « perdue »");
    assert!(refus(&mut p, demande("auto", 0, 1)).contains("un peu"));
    let vide = Parc::default().demander("a", demande("auto", 1, 1));
    assert_eq!(vide, Err("aucune machine".into()));
    assert_eq!(p.en_attente(), vec![]);
}

#[test]
fn une_machine_choisit_ses_projets_et_ses_genres() {
    let mut p = parc();
    let pc = Machine {
        projets: Some(["autre".to_string()].into()),
        plafonds: [(Genre::Bureau, 0), (Genre::Fil, 1)].into(),
        ..machine(8, 8000)
    };
    p.regler_machine("pc", pc).unwrap();
    let r = p.demander("a", demande("seulement:pc", 1, 1000));
    assert_eq!(r, Err("« pc » n'accepte pas ce projet".into()));
    let mut d = demande("seulement:pc", 1, 1000);
    d.projet = "autre".into();
    let bureau = Demande {
        genre: Genre::Bureau,
        ..d.clone()
    };
    let r = p.demander("a", bureau);
    assert_eq!(r, Err("« pc » n'accepte pas de bureaux".into()));
    assert_eq!(p.demander("a", d.clone()), place("pc"));
    // Un autre genre n'entre pas dans le plafond des fils.
    let recette = Demande {
        genre: Genre::Recette,
        ..d.clone()
    };
    assert_eq!(p.demander("r", recette), place("pc"));
    let raison = attente(p.demander("b", d));
    assert_eq!(raison, "« pc » a déjà ses 1 fils");
    assert_eq!(p.rendre("a"), servis(&[("b", "pc")]));
}

#[test]
fn faute_de_place_on_attend_et_on_dit_pourquoi() {
    let mut p = parc();
    p.demander("a", demande("seulement:serveur", 3, 3500))
        .unwrap();
    let raison = attente(p.demander("b", demande("seulement:serveur", 2, 100)));
    assert_eq!(
        raison,
        "« serveur » n'a plus que 1 cœurs libres, il en faut 2"
    );
    let raison = attente(p.demander("c", demande("seulement:serveur", 1, 501)));
    assert_eq!(
        raison,
        "« serveur » n'a plus que 500 Mo libres, il en faut 501"
    );
    // Juste ce qui reste.
    let d = p.demander("d", demande("seulement:serveur", 1, 500));
    assert_eq!(d, place(SERVEUR));
    assert_eq!(p.rendre("a"), servis(&[("b", SERVEUR), ("c", SERVEUR)]));
}

#[test]
fn une_petite_demande_passe_devant_une_grosse_qui_n_entre_pas() {
    let mut p = parc();
    p.demander("a", demande("seulement:serveur", 1, 1000))
        .unwrap();
    p.demander("b", demande("seulement:serveur", 3, 1000))
        .unwrap();
    attente(p.demander("grosse", demande("seulement:serveur", 4, 1000)));
    attente(p.demander("petite", demande("seulement:serveur", 1, 1000)));
    assert_eq!(p.rendre("a"), servis(&[("petite", SERVEUR)]));
    // Une demande abandonnée quitte la file.
    assert_eq!(p.rendre("grosse"), vec![]);
    assert_eq!(p.en_attente(), vec![]);
}

#[test]
fn un_meme_nom_ne_sert_qu_une_fois() {
    let mut p = parc();
    p.demander("a", demande("auto", 4, 1000)).unwrap();
    assert!(p.demander("a", demande("auto", 1, 1)).is_err());
    attente(p.demander("b", demande("seulement:serveur", 1, 1)));
    assert!(p.demander("b", demande("auto", 1, 1)).is_err());
}

#[test]
fn les_instances_d_un_agent_comptent_sur_toutes_les_machines() {
    let mut p = parc();
    assert_eq!(p.regler_agent("p", "x", Some(2)), vec![]);
    p.demander("a", agent("seulement:pc", "x")).unwrap();
    p.demander("b", agent("auto", "x")).unwrap();
    let raison = attente(p.demander("c", agent("auto", "x")));
    assert_eq!(raison, "cet agent a déjà ses 2 instances en parallèle");
    // Un autre agent, ou le même nom dans un autre projet, n'est pas gêné.
    assert_eq!(p.demander("d", agent("auto", "y")), place(SERVEUR));
    let mut ailleurs = agent("auto", "x");
    ailleurs.projet = "q".into();
    p.regler_agent("q", "x", Some(1));
    assert_eq!(p.demander("e", ailleurs), place(SERVEUR));
    assert_eq!(p.regler_agent("p", "x", None), servis(&[("c", SERVEUR)]));
}

#[test]
fn un_fil_qui_attend_les_siens_rend_sa_place_puis_la_reprend_d_abord() {
    let mut p = parc();
    p.regler_agent("p", "x", Some(1));
    p.demander("a", agent("seulement:serveur", "x")).unwrap();
    attente(p.demander("b", agent("seulement:serveur", "x")));
    assert_eq!(p.suspendre("a"), servis(&[("b", SERVEUR)]));
    // Rien de « a » n'est plus compté.
    assert_eq!(p.pris(SERVEUR), (Coeurs::milliemes(1000), 1000));
    attente(p.demander("c", agent("auto", "x")));
    let raison = attente(p.reprendre("a"));
    assert_eq!(raison, "cet agent a déjà ses 1 instances en parallèle");
    attente(p.reprendre("a"));
    let file: Vec<_> = p.en_attente().into_iter().map(|a| a.0).collect();
    assert_eq!(file, ["a", "c"]);
    assert_eq!(p.rendre("b"), servis(&[("a", SERVEUR)]));
    assert_eq!(p.reprendre("a"), place(SERVEUR));
    assert!(p.reprendre("perdu").is_err());
}

#[test]
fn une_reprise_attend_des_coeurs_ou_sa_machine() {
    let mut p = parc();
    for id in ["a", "b"] {
        p.demander(id, demande("seulement:serveur", 2, 1000))
            .unwrap();
        p.suspendre(id);
    }
    p.demander("c", demande("seulement:serveur", 3, 1000))
        .unwrap();
    let raison = attente(p.reprendre("b"));
    assert_eq!(
        raison,
        "« serveur » n'a plus que 1 cœurs libres, il en faut 2"
    );
    attente(p.reprendre("a"));
    let file: Vec<_> = p.en_attente().into_iter().map(|a| a.0).collect();
    assert_eq!(file, ["b", "a"]);
    // De nouveau en pause, elle n'attend plus.
    p.suspendre("b");
    assert_eq!(p.rendre("c"), servis(&[("a", SERVEUR)]));
    let eteint = Machine {
        allumee: false,
        ..machine(4, 4000)
    };
    p.regler_machine(SERVEUR, eteint).unwrap();
    assert_eq!(attente(p.reprendre("b")), "« serveur » est éteinte");
}

#[test]
fn eteindre_fait_partir_ce_qui_peut_dans_l_ordre_d_arrivee() {
    let mut p = parc();
    p.demander("reste", demande("seulement:serveur", 1, 1000))
        .unwrap();
    p.demander("z", demande("prefere:pc", 2, 1000)).unwrap();
    p.demander("lie", demande("seulement:pc", 1, 1000)).unwrap();
    p.demander("a", demande("prefere:pc", 1, 1000)).unwrap();
    p.demander("m", demande("prefere:pc", 1, 1000)).unwrap();
    p.suspendre("a");
    attente(p.demander("vieille", demande("seulement:serveur", 4, 1000)));
    let departs = p.eteindre("pc").unwrap();
    let vers = |id: &str, vers| Depart {
        id: id.into(),
        vers,
    };
    assert_eq!(departs[0], vers("z", Reponse::Place(SERVEUR.into())));
    let lie = Reponse::Attente("« pc » est éteinte".into());
    assert_eq!(departs[1], vers("lie", lie));
    assert_eq!(departs[2], vers("a", Reponse::Place(SERVEUR.into())));
    // « a » est toujours en pause : ses cœurs servent à « m ».
    assert_eq!(departs[3], vers("m", Reponse::Place(SERVEUR.into())));
    assert_eq!(p.pris(SERVEUR), (Coeurs::milliemes(4000), 3000));
    assert_eq!(p.pris("pc"), (Coeurs::default(), 0));
    let file: Vec<_> = p.en_attente().into_iter().map(|a| a.0).collect();
    assert_eq!(file, ["lie", "vieille"]);
    assert!(p.eteindre("perdue").is_err());
}

#[test]
fn des_limites_baissees_n_arretent_rien() {
    let mut p = parc();
    p.demander("a", demande("seulement:serveur", 4, 4000))
        .unwrap();
    p.regler_machine(SERVEUR, machine(2, 2000)).unwrap();
    assert_eq!(p.machine_de("a"), Some(SERVEUR));
    let raison = attente(p.demander("b", demande("seulement:serveur", 1, 1000)));
    assert_eq!(
        raison,
        "« serveur » n'a plus que 0 cœurs libres, il en faut 1"
    );
    // En pause, elle laisse la place, puis ne tient plus dans la machine.
    assert_eq!(p.suspendre("a"), servis(&[("b", SERVEUR)]));
    assert_eq!(
        attente(p.reprendre("a")),
        "« serveur » offre 2 cœurs et 2000 Mo, il en faut 4 et 4000"
    );
    assert!(p.regler_machine("Mon PC", machine(1, 1)).is_err());
}

#[test]
fn ce_qui_attend_apres_l_extinction_garde_son_ordre() {
    let mut p = parc();
    for id in ["b", "a"] {
        p.demander(id, demande("seulement:pc", 1, 1000)).unwrap();
    }
    p.eteindre("pc").unwrap();
    let file: Vec<_> = p.en_attente().into_iter().map(|a| a.0).collect();
    assert_eq!(file, ["b", "a"]);
}

#[test]
fn des_agents_au_repos_ne_bloquent_personne() {
    let mut p = parc();
    let limitee = Machine {
        plafonds: [(Genre::Fil, 2)].into(),
        ..machine(4, 4000)
    };
    p.regler_machine(SERVEUR, limitee).unwrap();
    for i in 0..50 {
        let id = i.to_string();
        let r = p.demander(&id, demande("seulement:serveur", 2, 2000));
        assert_eq!(r, place(SERVEUR));
        p.suspendre(&id);
    }
    // Au travail, ils se comptent : deux à la fois.
    assert_eq!(p.reprendre("0"), place(SERVEUR));
    assert_eq!(p.reprendre("1"), place(SERVEUR));
    assert_eq!(attente(p.reprendre("2")), "« serveur » a déjà ses 2 fils");
    assert_eq!(p.suspendre("0"), servis(&[("2", SERVEUR)]));
}

#[test]
fn un_agent_au_repos_le_reste_quand_sa_machine_s_eteint() {
    let mut p = parc();
    p.demander("a", demande("seulement:pc", 1, 1000)).unwrap();
    p.suspendre("a");
    p.eteindre("pc").unwrap();
    let retour = p.regler_machine("pc", machine(8, 8000)).unwrap();
    assert_eq!(retour, servis(&[("a", "pc")]));
    assert_eq!(p.pris("pc"), (Coeurs::default(), 0));
}

#[test]
fn les_reglages_d_une_machine_se_relisent() {
    let texte = r#"{"coeurs":8.0,"memoire_mo":16000,"gpu":true,"allumee":true,"plafonds":{"bureau":2},"projets":["p"]}"#;
    let m: Machine = serde_json::from_str(texte).unwrap();
    assert_eq!(serde_json::to_string(&m).unwrap(), texte);
    let courte: Machine = serde_json::from_str(r#"{"coeurs":1,"memoire_mo":1}"#).unwrap();
    assert!(!courte.allumee && !courte.gpu && courte.projets.is_none());
}

#[test]
fn une_machine_oubliee_ne_prend_plus_rien() {
    let mut p = parc();
    p.oublier_machine("pc");
    assert_eq!(p.machines().count(), 1);
    assert!(p.demander("a", demande("seulement:pc", 1, 1)).is_err());
    assert_eq!(p.demander("b", demande("prefere:pc", 1, 1)), place(SERVEUR));
}

#[test]
fn une_machine_coupee_reste_connue_et_se_fait_attendre() {
    let mut p = parc();
    p.couper("pc");
    p.couper("inconnue");
    let pc = p.machines().find(|(nom, _)| *nom == "pc").unwrap().1;
    assert_eq!(
        (pc.allumee, pc.memoire_mo),
        (false, machine(8, 8000).memoire_mo)
    );
    let attend = p.demander("a", demande("seulement:pc", 1, 1)).unwrap();
    assert!(matches!(attend, Reponse::Attente(_)));
    let servi = p.regler_machine("pc", machine(8, 8000)).unwrap();
    assert_eq!(servi, servis(&[("a", "pc")]));
}
