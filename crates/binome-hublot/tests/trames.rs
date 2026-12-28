//! Le découpage de la socket en messages.

use binome_hublot::trames::{Decoupeur, LONGUEUR_MAX, encadrer};

#[test]
fn encadrer_met_la_longueur_devant() {
    assert_eq!(encadrer(b"abc"), b"\0\0\0\x03abc");
    assert_eq!(encadrer(b""), b"\0\0\0\0");
}

#[test]
fn des_messages_recus_octet_par_octet() {
    let mut d = Decoupeur::default();
    let flux = [encadrer(b"abc"), encadrer(b""), encadrer(&[7; 300])].concat();
    let mut lus = Vec::new();
    for o in flux {
        d.ajouter(&[o]);
        // Un seul message peut finir sur cet octet.
        lus.extend(d.suivant().unwrap());
    }
    assert_eq!(lus, [b"abc".to_vec(), vec![], vec![7; 300]]);
}

#[test]
fn plusieurs_messages_d_un_coup_et_un_reste() {
    let mut d = Decoupeur::new();
    assert_eq!(d.suivant(), Ok(None));
    let mut flux = [encadrer(b"un"), encadrer(b"deux")].concat();
    flux.extend(b"\0\0\0\x02x");
    d.ajouter(&flux);
    assert_eq!(d.suivant(), Ok(Some(b"un".to_vec())));
    // Ajouter au milieu ne perd rien.
    d.ajouter(b"y");
    assert_eq!(d.suivant(), Ok(Some(b"deux".to_vec())));
    assert_eq!(d.suivant(), Ok(Some(b"xy".to_vec())));
    assert_eq!(d.suivant(), Ok(None));
}

#[test]
fn seize_mio_au_plus() {
    assert_eq!(LONGUEUR_MAX, 16_777_216);
    let mut d = Decoupeur::new();
    d.ajouter(&encadrer(&vec![1; LONGUEUR_MAX]));
    assert_eq!(d.suivant().unwrap().unwrap().len(), LONGUEUR_MAX);

    // La longueur seule suffit au refus, et il est définitif.
    d.ajouter(&16_777_217u32.to_be_bytes());
    assert!(d.suivant().is_err());
    d.ajouter(&encadrer(b"abc"));
    assert!(d.suivant().is_err());
}
