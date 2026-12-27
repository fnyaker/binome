use super::*;
use crate::schema::ROOT_CANVAS;
use loro::ExportMode;

fn projet() -> LoroDoc {
    let doc = LoroDoc::new();
    ops::init_project(&doc, "p").unwrap();
    doc
}

fn poser(doc: &LoroDoc, genre: &str, (x, y, w, h): Boite) -> String {
    ops::create_element(doc, ROOT_CANVAS, genre, x, y, w, h, genre).unwrap()
}

fn note(doc: &LoroDoc, x: f64, y: f64) -> String {
    poser(doc, "note", (x, y, 100.0, 50.0))
}

fn info(doc: &LoroDoc, id: &str) -> ElementInfo {
    ops::element_info(doc, id).unwrap()
}

fn coin(doc: &LoroDoc, id: &str) -> (f64, f64) {
    let e = info(doc, id);
    (e.x, e.y)
}

fn dans(doc: &LoroDoc, id: &str) -> Option<String> {
    info(doc, id).cadre
}

fn ids(doc: &LoroDoc, cadre: &str) -> Vec<String> {
    contenu(doc, cadre).into_iter().map(|e| e.id).collect()
}

#[test]
fn a_frame_surrounds_what_it_groups() {
    let doc = projet();
    let (a, b, c) = (
        note(&doc, 0.0, 0.0),
        note(&doc, 200.0, 100.0),
        note(&doc, 900.0, 0.0),
    );
    let f = creer(&doc, ROOT_CANVAS, "Idées", &[b.clone(), a.clone()]).unwrap();
    let e = info(&doc, &f);
    assert_eq!(
        (e.kind.as_str(), e.text.as_str(), e.plie),
        ("cadre", "Idées", false)
    );
    assert_eq!(e.boite(), (-24.0, -68.0, 348.0, 242.0));
    assert_eq!(ids(&doc, &f), [a.clone(), b]);
    assert_eq!(dans(&doc, &c), None);
    assert_eq!(coin(&doc, &a), (0.0, 0.0));
    // Un élément n'est pas un cadre.
    assert!(contenu(&doc, &a).is_empty());
    assert!(contenu(&doc, "absent").is_empty());
    // Vide, il va à la première place libre.
    let vide = creer(&doc, ROOT_CANVAS, "Vide", &[]).unwrap();
    let e = info(&doc, &vide);
    assert_eq!((e.w, e.h), VIDE);
    let touche = |o: &str| places::se_touchent(e.boite(), info(&doc, o).boite(), 0.0);
    assert!(!touche(&f) && !touche(&c));
}

#[test]
fn a_frame_takes_neither_a_frame_nor_an_element_from_elsewhere() {
    let doc = projet();
    let n = note(&doc, 0.0, 0.0);
    let f = creer(&doc, ROOT_CANVAS, "F", std::slice::from_ref(&n)).unwrap();
    let (sous, _) = ops::create_subcanvas(&doc, ROOT_CANVAS, "S", 900.0, 0.0).unwrap();
    let loin = ops::create_note(&doc, &sous, 0.0, 0.0, "x").unwrap();
    let combien = || ops::elements_of(&doc, ROOT_CANVAS).len();
    let avant = combien();
    for (l, dit) in [
        (
            vec![n.clone(), f.clone()],
            format!("Un cadre n'entre pas dans un autre cadre ({f})."),
        ),
        (
            vec![n.clone(), loin.clone()],
            format!("L'élément {loin} n'est pas sur le canevas du cadre."),
        ),
    ] {
        let refus = |r: Result<()>| match r {
            Err(CoreError::Refus(m)) => m,
            autre => panic!("{autre:?}"),
        };
        assert_eq!(refus(creer(&doc, ROOT_CANVAS, "G", &l).map(|_| ())), dit);
        assert_eq!(refus(ajouter(&doc, &f, &l)), dit);
    }
    assert!(creer(&doc, ROOT_CANVAS, "G", &["absent".into()]).is_err());
    assert!(ajouter(&doc, &n, &[]).is_err());
    assert!(plier(&doc, &n, true).is_err());
    assert_eq!(combien(), avant);
    // Écrit de force, un cadre dans un cadre ne compte pas.
    let g = creer(&doc, ROOT_CANVAS, "G", &[]).unwrap();
    ops::marquer(&doc, &g, "cadre", &f).unwrap();
    assert_eq!(dans(&doc, &g), None);
}

#[test]
fn an_element_belongs_where_its_centre_falls() {
    let doc = projet();
    let f = poser(&doc, "cadre", (100.0, 100.0, 400.0, 300.0));
    // Le bord gauche et le haut comptent, la droite et le bas non.
    for ((x, y), dedans) in [
        ((50.0, 75.0), true),
        ((49.0, 75.0), false),
        ((50.0, 74.0), false),
        ((449.0, 374.0), true),
        ((450.0, 374.0), false),
        ((449.0, 375.0), false),
    ] {
        let n = note(&doc, x, y);
        assert_eq!(dans(&doc, &n).is_some(), dedans, "{x} {y}");
    }
    // Déplacé dehors, il en sort ; dedans, il y entre.
    let n = note(&doc, 200.0, 200.0);
    deplacer(&doc, &n, 900.0, 200.0).unwrap();
    assert_eq!((coin(&doc, &n), dans(&doc, &n)), ((900.0, 200.0), None));
    deplacer(&doc, &n, 210.0, 200.0).unwrap();
    assert_eq!(dans(&doc, &n), Some(f.clone()));
    // Un cadre n'entre nulle part, et ne prend pas ce qu'il recouvre.
    let g = poser(&doc, "cadre", (150.0, 150.0, 200.0, 200.0));
    assert_eq!(dans(&doc, &g), None);
    assert_eq!(dans(&doc, &n), Some(f.clone()));
    // Un autre canevas n'est pas concerné.
    let (sous, _) = ops::create_subcanvas(&doc, ROOT_CANVAS, "S", 900.0, 0.0).unwrap();
    let loin = ops::create_note(&doc, &sous, 200.0, 200.0, "x").unwrap();
    assert_eq!(dans(&doc, &loin), None);
}

#[test]
fn of_two_frames_the_front_one_wins_unless_the_element_is_already_home() {
    let doc = projet();
    let f = poser(&doc, "cadre", (0.0, 0.0, 400.0, 400.0));
    let n = note(&doc, 100.0, 100.0);
    let g = poser(&doc, "cadre", (0.0, 0.0, 400.0, 400.0));
    ops::element(&doc, &g).unwrap().insert("z", 5.0).unwrap();
    rejoindre(&doc, &n).unwrap();
    assert_eq!(dans(&doc, &n), Some(f.clone()));
    assert_eq!(dans(&doc, &note(&doc, 100.0, 100.0)), Some(g.clone()));
    ops::element(&doc, &f).unwrap().insert("z", 6).unwrap();
    assert_eq!(dans(&doc, &note(&doc, 100.0, 100.0)), Some(f.clone()));
    // Au même rang, toujours le même.
    ops::element(&doc, &g).unwrap().insert("z", 6).unwrap();
    assert_eq!(
        dans(&doc, &note(&doc, 100.0, 100.0)),
        Some(f.clone().max(g))
    );
}

#[test]
fn a_folded_frame_keeps_its_own_and_takes_nothing() {
    let doc = projet();
    let f = poser(&doc, "cadre", (0.0, 0.0, 400.0, 400.0));
    let n = note(&doc, 100.0, 100.0);
    plier(&doc, &f, true).unwrap();
    assert!(info(&doc, &f).plie);
    assert_eq!(info(&doc, &f).h, 400.0);
    assert_eq!(dans(&doc, &note(&doc, 100.0, 100.0)), None);
    deplacer(&doc, &n, 120.0, 100.0).unwrap();
    assert_eq!(dans(&doc, &n), Some(f.clone()));
    plier(&doc, &f, false).unwrap();
    plier(&doc, &f, false).unwrap();
    assert!(!info(&doc, &f).plie);
    assert_eq!(dans(&doc, &note(&doc, 100.0, 100.0)), Some(f));
}

#[test]
fn moving_a_frame_moves_what_it_holds() {
    let doc = projet();
    let (a, b) = (note(&doc, 0.0, 0.0), note(&doc, 900.0, 0.0));
    let f = creer(&doc, ROOT_CANVAS, "F", std::slice::from_ref(&a)).unwrap();
    // Sous l'arrivée du cadre, une carte libre le reste.
    deplacer(&doc, &f, 876.0, -58.0).unwrap();
    assert_eq!(coin(&doc, &f), (876.0, -58.0));
    assert_eq!(coin(&doc, &a), (900.0, 10.0));
    assert_eq!(coin(&doc, &b), (900.0, 0.0));
    assert_eq!((dans(&doc, &a), dans(&doc, &b)), (Some(f), None));
}

#[test]
fn fitting_a_frame_hugs_its_content() {
    let doc = projet();
    let f = poser(&doc, "cadre", (0.0, 0.0, 900.0, 900.0));
    ajuster(&doc, &f).unwrap();
    assert_eq!(info(&doc, &f).boite(), (0.0, 0.0, 900.0, 900.0));
    note(&doc, 100.0, 200.0);
    ajuster(&doc, &f).unwrap();
    assert_eq!(info(&doc, &f).boite(), (76.0, 132.0, 148.0, 142.0));
}

#[test]
fn what_comes_from_elsewhere_lines_up_under_the_content() {
    let doc = projet();
    let f = poser(&doc, "cadre", (0.0, 0.0, 272.0, 200.0));
    let la = note(&doc, 24.0, 68.0);
    let (a, b) = (note(&doc, 2000.0, 10.0), note(&doc, 1000.0, 0.0));
    ajouter(&doc, &f, &[a.clone(), b.clone()]).unwrap();
    assert_eq!(coin(&doc, &la), (24.0, 68.0));
    assert_eq!(
        (coin(&doc, &b), coin(&doc, &a)),
        ((24.0, 142.0), (148.0, 142.0))
    );
    assert_eq!(ids(&doc, &f), [la.clone(), b.clone(), a.clone()]);
    // Il s'est agrandi juste ce qu'il faut, vers le bas.
    assert_eq!(info(&doc, &f).boite(), (0.0, 0.0, 272.0, 216.0));
    // Déjà dedans sans en faire partie, il entre sans bouger.
    retirer(&doc, std::slice::from_ref(&a)).unwrap();
    assert_eq!((dans(&doc, &a), coin(&doc, &a)), (None, (148.0, 142.0)));
    ajouter(&doc, &f, std::slice::from_ref(&a)).unwrap();
    assert_eq!(
        (dans(&doc, &a), coin(&doc, &a)),
        (Some(f.clone()), (148.0, 142.0))
    );
    // Le nouveau venu contourne celui qui entre sans bouger.
    retirer(&doc, &[a.clone(), b.clone()]).unwrap();
    let c = note(&doc, 3000.0, 0.0);
    ajouter(&doc, &f, &[c.clone(), b.clone()]).unwrap();
    assert_eq!(
        (coin(&doc, &b), coin(&doc, &c)),
        ((24.0, 142.0), (148.0, 142.0))
    );
    // Dans un cadre vide, sous son titre.
    let g = poser(&doc, "cadre", (5000.0, 0.0, 300.0, 300.0));
    ajouter(&doc, &g, std::slice::from_ref(&c)).unwrap();
    assert_eq!(coin(&doc, &c), (5024.0, 68.0));
    assert_eq!(info(&doc, &g).boite(), (5000.0, 0.0, 300.0, 300.0));
}

#[test]
fn what_sticks_out_of_a_frame_comes_inside() {
    // À cheval sur le bord droit, ou sur le bas : pas entière dans le cadre.
    for (x, y) in [(310.0, 100.0), (100.0, 360.0)] {
        let doc = projet();
        let n = note(&doc, x, y);
        let f = poser(&doc, "cadre", (0.0, 0.0, 400.0, 400.0));
        ajouter(&doc, &f, std::slice::from_ref(&n)).unwrap();
        assert_eq!(coin(&doc, &n), (24.0, 68.0), "{x} {y}");
        assert_eq!(info(&doc, &f).boite(), (0.0, 0.0, 400.0, 400.0));
    }
}

#[test]
fn rows_in_a_frame_leave_its_margins_free() {
    // Il manque un pixel pour deux notes côte à côte entre les marges.
    let doc = projet();
    let (a, b) = (note(&doc, 1000.0, 0.0), note(&doc, 2000.0, 0.0));
    let f = poser(&doc, "cadre", (0.0, 0.0, 271.0, 400.0));
    let attendu = [(24.0, 68.0), (24.0, 142.0)];
    ajouter(&doc, &f, &[a.clone(), b.clone()]).unwrap();
    assert_eq!([&a, &b].map(|e| coin(&doc, e)), attendu);
    ops::move_element(&doc, &a, 30.0, 80.0).unwrap();
    ops::move_element(&doc, &b, 60.0, 300.0).unwrap();
    ranger(&doc, Quoi::Cadre(&f)).unwrap();
    assert_eq!([&a, &b].map(|e| coin(&doc, e)), attendu);
}

#[test]
fn a_tidied_choice_stops_at_the_margin_of_its_frame() {
    // Pile jusqu'à la marge, deux notes tiennent ; un pixel de plus, non.
    for (x, attendu) in [(152.0, (276.0, 100.0)), (153.0, (153.0, 174.0))] {
        let doc = projet();
        let f = poser(&doc, "cadre", (100.0, 0.0, 300.0, 500.0));
        let (a, b) = (note(&doc, x, 100.0), note(&doc, 200.0, 300.0));
        ranger(&doc, Quoi::Elements(&[a.clone(), b.clone()])).unwrap();
        assert_eq!((coin(&doc, &a), coin(&doc, &b)), ((x, 100.0), attendu));
        assert_eq!(dans(&doc, &b), Some(f));
    }
}

#[test]
fn a_frame_that_already_holds_everything_is_not_written() {
    let doc = projet();
    let f = poser(&doc, "cadre", (0.0, 0.0, 400.0, 400.0));
    let n = note(&doc, 100.0, 100.0);
    // Le navigateur écrit des entiers : la même taille, pas la même valeur.
    let e = ops::element(&doc, &f).unwrap();
    for (cle, v) in [("x", 0), ("y", 0), ("w", 400), ("h", 400)] {
        e.insert(cle, v).unwrap();
    }
    doc.commit();
    let avant = doc.oplog_vv();
    ajouter(&doc, &f, std::slice::from_ref(&n)).unwrap();
    doc.commit();
    assert_eq!(doc.oplog_vv(), avant);
}

#[test]
fn a_canvas_is_tidied_with_its_frames_as_blocks() {
    let doc = projet();
    let a = note(&doc, 10.0, 0.0);
    let f = creer(&doc, ROOT_CANVAS, "F", std::slice::from_ref(&a)).unwrap();
    // Le cadre va de (-14, -68), sur 148 par 142.
    let (b, c) = (note(&doc, 700.0, -30.0), note(&doc, 300.0, 500.0));
    let bouges = ranger(&doc, Quoi::Canevas(ROOT_CANVAS)).unwrap();
    assert_eq!(bouges, [b.clone(), c.clone()]);
    assert_eq!(coin(&doc, &f), (-14.0, -68.0));
    assert_eq!(coin(&doc, &b), (158.0, -68.0));
    assert_eq!(coin(&doc, &c), (282.0, -68.0));
    assert_eq!(
        (dans(&doc, &a), coin(&doc, &a)),
        (Some(f.clone()), (10.0, 0.0))
    );
    // Rangé, il ne bouge plus.
    assert!(ranger(&doc, Quoi::Canevas(ROOT_CANVAS)).unwrap().is_empty());
    // Un cadre qui bouge emporte son contenu.
    let tete = note(&doc, -500.0, -68.0);
    ranger(&doc, Quoi::Canevas(ROOT_CANVAS)).unwrap();
    assert_eq!(coin(&doc, &tete), (-500.0, -68.0));
    assert_eq!(
        (coin(&doc, &f), coin(&doc, &a)),
        ((-376.0, -68.0), (-352.0, 0.0))
    );
}

#[test]
fn a_frame_is_tidied_inside() {
    let doc = projet();
    let f = poser(&doc, "cadre", (0.0, 0.0, 272.0, 900.0));
    let (a, b, c) = (
        note(&doc, 150.0, 300.0),
        note(&doc, 30.0, 310.0),
        note(&doc, 40.0, 700.0),
    );
    let libre = note(&doc, 600.0, 0.0);
    assert_eq!(
        ranger(&doc, Quoi::Cadre(&f)).unwrap(),
        [b.clone(), a.clone(), c.clone()]
    );
    assert_eq!(
        [&b, &a, &c, &libre].map(|e| coin(&doc, e)),
        [(24.0, 68.0), (148.0, 68.0), (24.0, 142.0), (600.0, 0.0)]
    );
    assert_eq!(info(&doc, &f).boite(), (0.0, 0.0, 272.0, 216.0));
    assert!(ranger(&doc, Quoi::Cadre(&f)).unwrap().is_empty());
    assert!(ranger(&doc, Quoi::Cadre(&a)).is_err());
}

#[test]
fn a_choice_is_tidied_without_leaving_its_frame_nor_covering_the_rest() {
    let doc = projet();
    let f = poser(&doc, "cadre", (0.0, 0.0, 300.0, 200.0));
    let reste = note(&doc, 24.0, 68.0);
    let (a, b) = (note(&doc, 150.0, 100.0), note(&doc, 160.0, 140.0));
    let (c, d) = (note(&doc, 1000.0, 0.0), note(&doc, 1010.0, 400.0));
    let choix = [&a, &b, &c, &d, &d].map(Clone::clone);
    let mut bouges = ranger(&doc, Quoi::Elements(&choix)).unwrap();
    bouges.sort();
    let mut attendu = vec![b.clone(), d.clone()];
    attendu.sort();
    assert_eq!(bouges, attendu);
    assert_eq!(coin(&doc, &reste), (24.0, 68.0));
    assert_eq!(
        (coin(&doc, &a), coin(&doc, &b)),
        ((150.0, 100.0), (150.0, 174.0))
    );
    assert_eq!(
        (coin(&doc, &c), coin(&doc, &d)),
        ((1000.0, 0.0), (1124.0, 0.0))
    );
    // Le cadre a grandi pour les tenir.
    assert_eq!(info(&doc, &f).boite(), (0.0, 0.0, 300.0, 248.0));
    assert_eq!(dans(&doc, &b), Some(f.clone()));

    // Un cadre choisi avec ce qu'il contient se range d'un bloc, et ce qui n'est
    // pas choisi se contourne.
    let choix = [f.clone(), a.clone(), d.clone()];
    ranger(&doc, Quoi::Elements(&choix)).unwrap();
    assert_eq!(coin(&doc, &a), (150.0, 100.0));
    assert_eq!(coin(&doc, &d), (324.0, 0.0));
    assert!(ranger(&doc, Quoi::Elements(&["absent".into()])).is_err());
    assert!(ranger(&doc, Quoi::Elements(&[])).unwrap().is_empty());
}

#[test]
fn a_tidied_choice_goes_around_a_loose_element_in_its_way() {
    let doc = projet();
    let (a, mur, b) = (
        note(&doc, 0.0, 0.0),
        note(&doc, 130.0, 0.0),
        note(&doc, 0.0, 300.0),
    );
    ranger(&doc, Quoi::Elements(&[a.clone(), b.clone()])).unwrap();
    assert_eq!(coin(&doc, &mur), (130.0, 0.0));
    assert_eq!(coin(&doc, &b), (254.0, 0.0));
}

/// Deux copies du même projet, qui écrivent chacune de leur côté.
fn deux() -> (LoroDoc, LoroDoc) {
    let a = projet();
    a.set_peer_id(1).unwrap();
    poser(&a, "cadre", (0.0, 0.0, 400.0, 400.0));
    a.commit();
    let b = LoroDoc::new();
    b.set_peer_id(2).unwrap();
    b.import(&a.export(ExportMode::Snapshot).unwrap()).unwrap();
    (a, b)
}

fn reunir(a: &LoroDoc, b: &LoroDoc) {
    for (de, vers) in [(a, b), (b, a)] {
        de.commit();
        vers.import(&de.export(ExportMode::all_updates()).unwrap())
            .unwrap();
    }
    assert_eq!(a.get_deep_value(), b.get_deep_value());
}

#[test]
fn two_people_never_lose_an_element() {
    // La même carte dans deux cadres : un seul gagne, le même des deux côtés.
    let (a, b) = deux();
    let f = ops::elements_of(&a, ROOT_CANVAS).remove(0);
    let g = poser(&a, "cadre", (1000.0, 0.0, 400.0, 400.0));
    let n = note(&a, 600.0, 0.0);
    reunir(&a, &b);
    deplacer(&a, &n, 100.0, 100.0).unwrap();
    deplacer(&b, &n, 1100.0, 100.0).unwrap();
    reunir(&a, &b);
    let gagnant = dans(&a, &n).unwrap();
    assert!([&f, &g].contains(&&gagnant));
    assert_eq!(ids(&b, &gagnant), std::slice::from_ref(&n));

    // Un cadre effacé pendant qu'un autre y dépose : la carte est au canevas.
    let m = note(&b, 600.0, 200.0);
    reunir(&a, &b);
    ops::delete_element(&a, &f).unwrap();
    deplacer(&b, &m, 100.0, 200.0).unwrap();
    assert_eq!(dans(&b, &m), Some(f.clone()));
    reunir(&a, &b);
    for doc in [&a, &b] {
        assert_eq!((dans(doc, &m), coin(doc, &m)), (None, (100.0, 200.0)));
        assert!(!ops::elements_of(doc, ROOT_CANVAS).contains(&f));
    }
}

#[test]
fn an_element_whose_frame_is_elsewhere_is_out() {
    let doc = projet();
    let n = note(&doc, 0.0, 0.0);
    let f = creer(&doc, ROOT_CANVAS, "F", std::slice::from_ref(&n)).unwrap();
    let (sous, _) = ops::create_subcanvas(&doc, ROOT_CANVAS, "S", 900.0, 0.0).unwrap();
    ops::marquer(&doc, &n, "canvas", &sous).unwrap();
    assert_eq!(dans(&doc, &n), None);
    ops::marquer(&doc, &n, "canvas", ROOT_CANVAS).unwrap();
    assert_eq!(dans(&doc, &n), Some(f));
    let autre = note(&doc, 700.0, 0.0);
    ops::marquer(&doc, &n, "cadre", &autre).unwrap();
    assert_eq!(dans(&doc, &n), None);
}
