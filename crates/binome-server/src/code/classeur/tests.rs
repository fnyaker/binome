use std::io::Cursor;

use calamine::ExcelDateTimeType;
use zip::write::SimpleFileOptions;

use super::*;
use crate::code::banc::{Banc, refus};
use crate::code::contenu::Voulu;

fn lu(octets: Vec<u8>, feuille: &str, b: &Bornes) -> Result<Classeur, Echec> {
    let taille = octets.len() as u64;
    lire(Cursor::new(octets), taille, feuille, b)
}

fn archive(entrees: &[(&str, &str)]) -> Vec<u8> {
    let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (nom, texte) in entrees {
        z.start_file(*nom, SimpleFileOptions::default()).unwrap();
        z.write_all(texte.as_bytes()).unwrap();
    }
    z.finish().unwrap().into_inner()
}

const LIENS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const PRINCIPAL: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";

/// Un XLSX : le `sheetData` de chaque feuille, et les textes partagés.
fn xlsx(feuilles: &[(&str, &str)], textes: &[&str]) -> Vec<u8> {
    let (mut noms, mut liens) = (String::new(), String::new());
    let mut entrees: Vec<(String, String)> = Vec::new();
    for (i, (nom, donnees)) in feuilles.iter().enumerate() {
        let n = i + 1;
        noms += &format!("<sheet name=\"{nom}\" sheetId=\"{n}\" r:id=\"rId{n}\"/>");
        liens += &format!(
            "<Relationship Id=\"rId{n}\" Type=\"{LIENS}/worksheet\" Target=\"worksheets/sheet{n}.xml\"/>"
        );
        entrees.push((
            format!("xl/worksheets/sheet{n}.xml"),
            format!(
                "<worksheet xmlns=\"{PRINCIPAL}\"><sheetData>{donnees}</sheetData></worksheet>"
            ),
        ));
    }
    let partages: String = textes
        .iter()
        .map(|t| format!("<si><t>{t}</t></si>"))
        .collect();
    let paquet = "http://schemas.openxmlformats.org/package/2006/relationships";
    entrees.extend([
        (
            "_rels/.rels".into(),
            format!("<Relationships xmlns=\"{paquet}\"><Relationship Id=\"r\" Type=\"{LIENS}/officeDocument\" Target=\"xl/workbook.xml\"/></Relationships>"),
        ),
        (
            "xl/workbook.xml".into(),
            format!("<workbook xmlns=\"{PRINCIPAL}\" xmlns:r=\"{LIENS}\"><sheets>{noms}</sheets></workbook>"),
        ),
        (
            "xl/_rels/workbook.xml.rels".into(),
            format!("<Relationships xmlns=\"{paquet}\">{liens}</Relationships>"),
        ),
        (
            "xl/sharedStrings.xml".into(),
            format!("<sst xmlns=\"{PRINCIPAL}\">{partages}</sst>"),
        ),
        (
            "xl/styles.xml".into(),
            format!("<styleSheet xmlns=\"{PRINCIPAL}\"><cellXfs><xf numFmtId=\"0\"/><xf numFmtId=\"14\"/></cellXfs></styleSheet>"),
        ),
    ]);
    let entrees: Vec<(&str, &str)> = entrees.iter().map(|(n, t)| (&**n, &**t)).collect();
    archive(&entrees)
}

/// Un ODS dont voici les tables.
fn ods(tables: &str) -> Vec<u8> {
    archive(&[
        ("mimetype", "application/vnd.oasis.opendocument.spreadsheet"),
        (
            "content.xml",
            &format!(
                "<office:document-content><office:body><office:spreadsheet>{tables}</office:spreadsheet></office:body></office:document-content>"
            ),
        ),
    ])
}

fn enregistrement(sorte: u16, corps: &[u8]) -> Vec<u8> {
    let mut o = sorte.to_le_bytes().to_vec();
    o.extend((corps.len() as u16).to_le_bytes());
    o.extend(corps);
    o
}

fn texte_partage(t: &str) -> Vec<u8> {
    let mut o = (t.len() as u16).to_le_bytes().to_vec();
    o.push(0);
    o.extend(t.as_bytes());
    o
}

/// Un XLS : ses textes partagés, et les enregistrements de chaque feuille.
fn xls(textes: &[Vec<u8>], feuilles: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let bof = |sorte: u8| {
        let mut corps = [0u8; 16];
        corps[..4].copy_from_slice(&[0, 6, sorte, 0]);
        enregistrement(0x0809, &corps)
    };
    let mut sst = vec![0u8; 8];
    sst.extend(textes.iter().flatten());
    let entete = |ou: usize| {
        let mut ou = ou;
        let mut o = bof(5);
        for (nom, donnees) in feuilles {
            let mut corps = (ou as u32).to_le_bytes().to_vec();
            corps.extend([0, 0, nom.len() as u8, 0]);
            corps.extend(nom.as_bytes());
            o.extend(enregistrement(0x0085, &corps));
            ou += bof(0x10).len() + donnees.len() + 4;
        }
        o.extend(enregistrement(0x00FC, &sst));
        o.extend(enregistrement(0x000A, &[]));
        o
    };
    let mut flux = entete(entete(0).len());
    for (_, donnees) in feuilles {
        flux.extend(bof(0x10));
        flux.extend(donnees);
        flux.extend(enregistrement(0x000A, &[]));
    }
    dans_un_cfb("Workbook", &flux)
}

fn dans_un_cfb(nom: &str, flux: &[u8]) -> Vec<u8> {
    let mut f = cfb::CompoundFile::create(Cursor::new(Vec::new())).unwrap();
    f.create_stream(nom).unwrap().write_all(flux).unwrap();
    f.flush().unwrap();
    f.into_inner().into_inner()
}

/// L'en-tête d'une cellule d'un XLS : ligne, colonne, mise en forme.
fn ou(ligne: u16, colonne: u16) -> Vec<u8> {
    [ligne, colonne, 0]
        .iter()
        .flat_map(|n| n.to_le_bytes())
        .collect()
}

fn cite(ligne: u16, colonne: u16, texte: u32) -> Vec<u8> {
    enregistrement(
        0x00FD,
        &[ou(ligne, colonne), texte.to_le_bytes().to_vec()].concat(),
    )
}

fn grille(c: &Classeur) -> Vec<Vec<&str>> {
    let lignes = c.lignes.iter();
    lignes
        .map(|l| l.iter().map(String::as_str).collect())
        .collect()
}

#[test]
fn the_limits_are_those_of_the_docs() {
    assert_eq!((BORNES.lignes, BORNES.colonnes), (5000, 200));
    assert_eq!(BORNES.fichier, 52_428_800, "50 Mio");
    assert_eq!(BORNES.texte, 16_777_216);
    assert_eq!(BORNES.ancien, 20_971_520, "20 Mio");
    assert_eq!((BORNES.feuilles, BORNES.reste), (536_870_912, 67_108_864));
}

#[test]
fn a_number_shows_what_a_spreadsheet_keeps() {
    for (n, t) in [
        (0.0, "0"),
        (-0.0, "0"),
        (3.0, "3"),
        (0.1 + 0.2, "0.3"),
        (-1234.5, "-1234.5"),
        (1e14, "100000000000000"),
        (1e15, "1e15"),
        (1e-9, "0.000000001"),
        (2.5e-10, "2.5e-10"),
        (1e300, "1e300"),
    ] {
        assert_eq!(nombre(n), t, "{n:e}");
    }
}

#[test]
fn a_date_reads_as_a_date() {
    let d = |v, sorte| date(&ExcelDateTime::new(v, sorte, false));
    let heure = ExcelDateTimeType::DateTime;
    assert_eq!(d(45943.0, heure), "2025-10-13");
    assert_eq!(d(45943.5, heure), "2025-10-13 12:00");
    assert_eq!(d(45943.541, heure), "2025-10-13 12:59:02");
    assert_eq!(d(0.25, heure), "06:00");
    assert_eq!(d(1.0, heure), "1900-01-01");
    let duree = ExcelDateTimeType::TimeDelta;
    assert_eq!(d(1.5, duree), "36:00:00");
    assert_eq!(d(0.0, duree), "0:00:00");
    assert_eq!(d(-0.5 / 24.0, duree), "-0:30:00");
    assert_eq!(date_iso("2026-12-25T14:30:00"), "2026-12-25 14:30:00");
}

#[test]
fn an_xlsx_shows_its_sheets_and_the_values_of_one() {
    let o = xlsx(
        &[
            (
                "Ventes",
                r#"<row r="1"><c r="A1" t="s"><v>1</v></c><c r="C1" t="b"><v>1</v></c></row>
                   <row r="3"><c r="B3"><f>1+1</f><v>2.5</v></c><c r="C3" s="1"><v>45943</v></c>
                   <c r="D3" t="e"><v>#DIV/0!</v></c><c r="E3" t="inlineStr"><is><t>ici</t></is></c></row>"#,
            ),
            ("Vide", ""),
        ],
        &["rien", "Mois &amp; an"],
    );
    let c = lu(o.clone(), "", &BORNES).unwrap();
    assert_eq!(c.feuilles, ["Ventes", "Vide"]);
    assert_eq!((c.feuille.as_str(), c.tronque), ("Ventes", false));
    assert_eq!(
        grille(&c),
        [
            vec!["Mois & an", "", "VRAI", "", ""],
            vec!["", "", "", "", ""],
            vec!["", "2.5", "2025-10-13", "#DIV/0!", "ici"],
        ]
    );
    let c = lu(o.clone(), "Vide", &BORNES).unwrap();
    assert_eq!((c.feuille.as_str(), c.lignes.len()), ("Vide", 0));
    let (statut, texte) = refus(lu(o, "Autre", &BORNES));
    assert_eq!(statut, 404);
    assert_eq!(texte, "Feuille introuvable : « Autre ».");
}

#[test]
fn a_huge_sheet_says_what_is_missing() {
    let b = Bornes {
        lignes: 2,
        colonnes: 2,
        texte: 4,
        ..BORNES
    };
    let une = |cellules: &str| lu(xlsx(&[("F", cellules)], &[]), "", &b).unwrap();
    let c = une(r#"<row r="2"><c r="B2"><v>1</v></c></row>"#);
    assert_eq!(
        (grille(&c), c.tronque),
        (vec![vec!["", ""], vec!["", "1"]], false)
    );
    let c = une(r#"<row r="1"><c r="A1"><v>1</v></c><c r="C1"><v>2</v></c></row>"#);
    assert_eq!((grille(&c), c.tronque), (vec![vec!["1"]], true));
    let c =
        une(r#"<row r="1"><c r="A1"><v>1</v></c></row><row r="3"><c r="A3"><v>2</v></c></row>"#);
    assert_eq!((grille(&c), c.tronque), (vec![vec!["1"]], true));
    // Deux cellules aux deux bouts : rien n'est réservé entre elles.
    let c = lu(
        xlsx(
            &[(
                "F",
                r#"<row r="1"><c r="A1"><v>1</v></c></row><row r="1048576"><c r="XFD1048576"><v>2</v></c></row>"#,
            )],
            &[],
        ),
        "",
        &BORNES,
    );
    let c = c.unwrap();
    assert_eq!((grille(&c), c.tronque), (vec![vec!["1"]], true));
    // Un texte cité partout ne se recopie pas au-delà de la place.
    let cites = r#"<row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="s"><v>0</v></c></row>"#;
    let trop = lu(xlsx(&[("F", cites)], &["abc"]), "", &b).unwrap();
    assert_eq!((grille(&trop), trop.tronque), (vec![vec!["abc"]], true));
    let juste = lu(xlsx(&[("F", cites)], &["ab"]), "", &b).unwrap();
    assert_eq!(
        (grille(&juste), juste.tronque),
        (vec![vec!["ab", "ab"]], false)
    );
}

#[test]
fn a_trapped_archive_is_refused_before_it_is_read() {
    let o = xlsx(&[("F", "")], &[&"a".repeat(100_000)]);
    assert!(o.len() < 5_000, "{}", o.len());
    let reste = |reste| lu(o.clone(), "", &Bornes { reste, ..BORNES });
    assert_eq!(refus(reste(50_000)).0, 413);
    assert!(reste(110_000).is_ok());
    // Une feuille a sa propre place.
    let feuille = format!("<row r=\"1\"/>{}", " ".repeat(100_000));
    let o = xlsx(&[("F", &feuille)], &[]);
    let feuilles = |feuilles| lu(o.clone(), "", &Bornes { feuilles, ..BORNES });
    assert_eq!(refus(feuilles(50_000)).0, 413);
    assert!(feuilles(101_000).is_ok());
    let o = ods(&" ".repeat(100_000));
    let feuilles = Bornes {
        feuilles: 50_000,
        ..BORNES
    };
    assert_eq!(refus(lu(o, "", &feuilles)).0, 413);
    // La borne exacte, sur une entrée comptée à l'octet.
    let une = |place| {
        let mut z = ZipArchive::new(Cursor::new(archive(&[("a.xml", "12345")]))).unwrap();
        let b = Bornes {
            reste: place,
            ..BORNES
        };
        peser(&mut z, &b)
    };
    assert!(une(5).is_ok());
    assert!(une(4).is_err());
    // Une image n'est pas lue : elle ne compte pas.
    let mut z = ZipArchive::new(Cursor::new(archive(&[("xl/media/a.png", "12345")]))).unwrap();
    let rien = Bornes { reste: 0, ..BORNES };
    assert!(peser(&mut z, &rien).is_ok());
}

#[test]
fn a_file_too_big_or_unknown_is_refused() {
    let o = xlsx(&[("F", "")], &[]);
    let n = o.len() as u64;
    let fichier = |fichier| lu(o.clone(), "", &Bornes { fichier, ..BORNES });
    assert!(fichier(n).is_ok());
    assert_eq!(refus(fichier(n - 1)).0, 413);
    for faux in ["", "abc", "nom;prix\n1;2\n", "PK\x03\x04 coupée"] {
        let (statut, texte) = refus(lu(faux.into(), "", &BORNES));
        assert_eq!(statut, 400, "{faux}");
        assert!(texte.starts_with("Classeur illisible"), "{texte}");
    }
}

#[test]
fn an_ods_is_read_with_its_repetitions() {
    let o = ods(r#"<table:table table:name="Un &amp; deux">
             <table:table-row table:number-rows-repeated="2"><table:table-cell/></table:table-row>
             <table:table-row table:number-rows-repeated="2">
               <table:table-cell table:number-columns-repeated="2" office:value-type="string"><text:p>a<text:s text:c="2"/>b &lt;<text:span>c</text:span>&#33;</text:p><text:p>d</text:p></table:table-cell>
               <table:covered-table-cell/>
               <table:table-cell office:value-type="float" office:value="1234.50"><office:annotation><text:p>note</text:p></office:annotation><text:p>1 234,50 €</text:p></table:table-cell>
               <table:table-cell office:date-value="2026-12-25T14:30:00"><text:p>25/12/26</text:p></table:table-cell>
               <table:table-cell office:boolean-value="false"><text:p>FAUX</text:p></table:table-cell>
               <table:table-cell table:number-columns-repeated="16000"/>
             </table:table-row>
             <table:table-row table:number-rows-repeated="1048000"><table:table-cell/></table:table-row>
           </table:table>
           <table:table table:name="Autre"><table:table-row><table:table-cell><text:p>x</text:p></table:table-cell></table:table-row></table:table>"#);
    let c = lu(o.clone(), "", &BORNES).unwrap();
    assert_eq!(c.feuilles, ["Un & deux", "Autre"]);
    assert_eq!((c.feuille.as_str(), c.tronque), ("Un & deux", false));
    let rangee = vec![
        "a  b <c!\nd",
        "a  b <c!\nd",
        "",
        "1234.5",
        "2026-12-25 14:30:00",
        "FAUX",
    ];
    let vide = vec![""; 6];
    assert_eq!(grille(&c), [vide.clone(), vide, rangee.clone(), rangee]);
    let c = lu(o.clone(), "Autre", &BORNES).unwrap();
    assert_eq!((c.feuille.as_str(), grille(&c)), ("Autre", vec![vec!["x"]]));
    assert_eq!(refus(lu(o, "Non", &BORNES)).0, 404);
    let c = lu(ods(""), "", &BORNES).unwrap();
    assert_eq!(c, Classeur::default());
}

#[test]
fn an_ods_repeated_a_million_times_stays_small() {
    let b = Bornes {
        lignes: 3,
        colonnes: 2,
        ..BORNES
    };
    let table = |ligne: &str, cellule: &str| {
        ods(&format!(
            "<table:table table:name=\"F\"><table:table-row {ligne}><table:table-cell {cellule}><text:p>x</text:p></table:table-cell></table:table-row></table:table>"
        ))
    };
    let lignes = |n: usize| format!("table:number-rows-repeated=\"{n}\"");
    let colonnes = |n: usize| format!("table:number-columns-repeated=\"{n}\"");
    let c = lu(table(&lignes(3), &colonnes(2)), "", &b).unwrap();
    assert_eq!((grille(&c), c.tronque), (vec![vec!["x", "x"]; 3], false));
    let c = lu(table(&lignes(4), &colonnes(2)), "", &b).unwrap();
    assert_eq!((c.lignes.len(), c.tronque), (3, true));
    let c = lu(table(&lignes(3), &colonnes(3)), "", &b).unwrap();
    assert_eq!((c.lignes[0].len(), c.tronque), (2, true));
    let tout = usize::MAX;
    let c = lu(table(&lignes(tout), &colonnes(tout)), "", &b).unwrap();
    assert_eq!((c.lignes.len(), c.tronque), (3, true));
    // Une cellule après la dernière colonne, une ligne après la dernière.
    let loin = ods(
        "<table:table table:name=\"F\"><table:table-row><table:table-cell table:number-columns-repeated=\"2\"/><table:table-cell><text:p>x</text:p></table:table-cell></table:table-row></table:table>",
    );
    let c = lu(loin, "", &b).unwrap();
    assert_eq!((c.lignes.len(), c.tronque), (0, true));
    let loin = ods(
        "<table:table table:name=\"F\"><table:table-row table:number-rows-repeated=\"3\"/><table:table-row><table:table-cell><text:p>x</text:p></table:table-cell></table:table-row></table:table>",
    );
    let c = lu(loin, "", &b).unwrap();
    assert_eq!((c.lignes.len(), c.tronque), (0, true));
}

#[test]
fn an_old_workbook_shows_values_not_formulas() {
    let nombre_a = |l, c, n: f64| [ou(l, c), n.to_le_bytes().to_vec()].concat();
    // Une formule : sa valeur, des options, puis ses jetons (un nom).
    let formule = [
        nombre_a(1, 1, 4.0),
        vec![0; 6],
        vec![5, 0, 0x23, 1, 0, 0, 0],
    ]
    .concat();
    let feuille = [
        cite(0, 0, 0),
        cite(0, 1, 1),
        enregistrement(0x0203, &nombre_a(1, 0, 2.5)),
        enregistrement(0x0006, &formule),
        enregistrement(0x04BC, &[0xFF; 40]),
        cite(3, 2, 1),
    ]
    .concat();
    let textes = [texte_partage("Mois"), texte_partage("Total")];
    let o = xls(&textes, &[("Un", feuille), ("Deux", Vec::new())]);
    let c = lu(o.clone(), "", &BORNES).unwrap();
    assert_eq!(c.feuilles, ["Un", "Deux"]);
    assert_eq!(
        grille(&c),
        [
            vec!["Mois", "Total", ""],
            vec!["2.5", "4", ""],
            vec!["", "", ""],
            vec!["", "", "Total"],
        ]
    );
    let c = lu(o.clone(), "Deux", &BORNES).unwrap();
    assert_eq!((c.feuille.as_str(), c.lignes.len()), ("Deux", 0));
    assert_eq!(refus(lu(o.clone(), "Non", &BORNES)).0, 404);
    // Bornes : le fichier, les cellules, les textes recopiés.
    let n = o.len() as u64;
    let avec = |b| lu(o.clone(), "", &b).map(|c| c.feuille);
    assert!(
        avec(Bornes {
            ancien: n,
            ..BORNES
        })
        .is_ok()
    );
    assert_eq!(
        refus(avec(Bornes {
            ancien: n - 1,
            ..BORNES
        }))
        .0,
        413
    );
    assert_eq!(
        refus(avec(Bornes {
            cellules: 11,
            ..BORNES
        }))
        .0,
        413
    );
    // « Mois », « Total », « Total » : quatorze caractères.
    let mut flux = Vec::new();
    let mut f = cfb::CompoundFile::open(Cursor::new(o)).unwrap();
    f.open_stream("Workbook")
        .unwrap()
        .read_to_end(&mut flux)
        .unwrap();
    let texte = |texte| desamorcer(&mut flux.clone(), &Bornes { texte, ..BORNES });
    assert!(texte(4).is_ok(), "quatorze pour seize");
    assert_eq!(refus(texte(3)).0, 413, "quatorze pour douze");
}

#[test]
fn a_protected_workbook_says_so() {
    let o = dans_un_cfb("EncryptedPackage", b"chiffre");
    let (statut, texte) = refus(lu(o, "", &BORNES));
    assert_eq!(statut, 400);
    assert!(texte.contains("mot de passe"), "{texte}");
    let (statut, texte) = refus(lu(dans_un_cfb("WordDocument", b"x"), "", &BORNES));
    assert_eq!(statut, 400);
    assert!(texte.contains("ce n'est pas un classeur"), "{texte}");
}

#[test]
fn too_many_sheets_are_a_trap() {
    let feuille = enregistrement(biff::FEUILLE, &[0; 8]);
    assert!(desamorcer(&mut feuille.repeat(MAX_FEUILLES), &BORNES).is_ok());
    assert!(desamorcer(&mut feuille.repeat(MAX_FEUILLES + 1), &BORNES).is_err());
}

#[test]
fn a_shared_text_may_be_cut_between_two_records() {
    let entete = [0u8; 8];
    let un = |m: &[u8]| [&entete, m].concat();
    // « abcd » : deux lettres, puis deux lettres larges.
    let debut = un(&[4, 0, 0, b'a', b'b']);
    assert_eq!(longueurs(&[&debut, &[1, b'c', 0, b'd', 0]]), Some(vec![4]));
    // Deux textes, le premier large ; le second a une mise en forme (un
    // morceau de quatre octets) et une suite de trois octets, coupée.
    let o = un(&[
        1, 0, 1, b'a', 0, 2, 0, 12, 1, 0, 3, 0, 0, 0, b'x', b'y', 9, 9, 9, 9, 8,
    ]);
    assert_eq!(
        longueurs(&[&o, &[8, 8, 1, 0, 0, b'z']]),
        Some(vec![1, 2, 1])
    );
    assert_eq!(longueurs(&[&un(&[])]), Some(vec![]));
    // Large puis étroit, et le texte d'après ; deux morceaux de mise en forme.
    let debut = un(&[3, 0, 1, b'a', 0]);
    let suite = [0, b'b', b'c', 1, 0, 0, b'z'];
    assert_eq!(longueurs(&[&debut, &suite]), Some(vec![3, 1]));
    let o = un(&[1, 0, 8, 2, 0, b'a', 9, 9, 9, 9, 9, 9, 9, 9, 1, 0, 0, b'z']);
    assert_eq!(longueurs(&[&o]), Some(vec![1, 1]));
    // Abîmé : jamais une panique.
    assert_eq!(longueurs(&[&un(&[4, 0, 0, b'a'])]), None);
    assert_eq!(longueurs(&[&un(&[4, 0])]), None);
    assert_eq!(longueurs(&[&un(&[1, 0, 8])]), None);
    assert_eq!(longueurs(&[&un(&[1, 0, 4, 1])]), None);
    assert_eq!(longueurs(&[&[0; 3]]), None);
    assert_eq!(longueurs(&[&un(&[2, 0, 0, b'a']), &[]]), None);
}

#[test]
fn a_long_number_is_read_from_its_place() {
    assert_eq!(u32_a(&[9, 1, 2, 3, 4], 1), Some(0x0403_0201));
    assert_eq!(u32_a(&[1, 2, 3], 0), None);
}

#[test]
fn only_formulas_are_taken_out() {
    // Une formule trop courte pour en être une, une juste, une qui se répète.
    let courte = enregistrement(biff::FORMULE, &[7; 21]);
    let juste = |fin: u8| {
        let mut corps = [7; 22];
        corps[20..].fill(fin);
        enregistrement(biff::FORMULE, &corps)
    };
    let nombre = enregistrement(0x0203, &[7; 30]);
    let mut flux = [
        courte.clone(),
        nombre.clone(),
        juste(7),
        enregistrement(0x0221, &[7; 5]),
        nombre.clone(),
    ]
    .concat();
    desamorcer(&mut flux, &BORNES).unwrap();
    let attendu = [
        courte,
        nombre.clone(),
        juste(0),
        enregistrement(biff::RIEN, &[7; 5]),
        nombre,
    ];
    assert_eq!(flux, attendu.concat());
}

#[test]
fn the_shared_texts_are_weighed_with_their_next_records() {
    let un = Bornes { texte: 1, ..BORNES };
    let cite = |i: u8| enregistrement(biff::TEXTE_CITE, &[0, 0, 0, 0, 0, 0, i, 0, 0, 0]);
    let peser = |o: &[Vec<u8>]| desamorcer(&mut o.concat(), &un).map_err(|e| refus::<()>(Err(e)).0);
    // « abcde », coupé en trois : deux suites se suivent.
    let textes = [
        enregistrement(biff::TEXTES, &[0, 0, 0, 0, 0, 0, 0, 0, 5, 0, 0, b'a']),
        enregistrement(biff::SUITE, &[0, b'b']),
        enregistrement(biff::SUITE, &[0, b'c', b'd', b'e', 4, 0, 0, 1, 2, 3, 4]),
    ]
    .concat();
    assert_eq!(peser(&[textes.clone(), cite(1)]), Ok(()), "quatre, juste");
    assert_eq!(peser(&[textes.clone(), cite(0)]), Err(413), "cinq");
    // La suite d'autre chose n'est pas un texte.
    let autre = [
        enregistrement(0x0203, &[]),
        enregistrement(biff::SUITE, &[9, 0]),
    ]
    .concat();
    assert_eq!(peser(&[textes.clone(), autre, cite(1)]), Ok(()));
    // Une cellule trop courte ne cite rien, surtout pas ce qui la suit.
    let courte = enregistrement(biff::TEXTE_CITE, &[0; 6]);
    assert_eq!(peser(&[textes, courte, enregistrement(0, &[])]), Ok(()));
}

#[test]
fn a_text_grows_up_to_its_limit() {
    let mut c = Cellule::default();
    c.ajouter("abc", 4);
    c.ajouter("de", 4);
    assert_eq!(c.texte, "abc");
    c.ajouter("d", 4);
    assert_eq!(c.texte, "abcd");
    c.ajouter("e", 4);
    assert_eq!(c.texte, "abcd", "un de trop");
}

#[test]
fn what_is_beside_the_text_of_a_cell_is_not_its_value() {
    let note = "<text:p>non<text:s/><text:tab/><text:line-break/>&amp;</text:p>";
    let lue = |cellule: &str| {
        let o = ods(&format!(
            "<table:table table:name=\"F\"><table:table-row><table:table-cell>{cellule}</table:table-cell><table:table-cell><text:p>fin</text:p></table:table-cell></table:table-row></table:table>"
        ));
        lu(o, "", &BORNES).unwrap().lignes
    };
    let seule = |t: &str| vec![vec![t.to_string(), "fin".to_string()]];
    assert_eq!(
        lue("\n <text:p>a<text:tab/>b<text:line-break/>c</text:p>\n &amp; <text:p>d</text:p>\n"),
        seule("a\tb\nc\nd")
    );
    let apart = format!("<office:annotation>{note}</office:annotation>");
    assert_eq!(lue(&format!("{apart}<text:p>a</text:p>")), seule("a"));
    assert_eq!(lue(&format!("<text:p>a{apart}b</text:p>")), seule("ab"));
    // Une table dans la cellule : ni lignes, ni cellules de plus.
    let table = format!(
        "<table:table><table:table-row><table:table-cell>{note}{apart}</table:table-cell></table:table-row></table:table>"
    );
    assert_eq!(lue(&format!("{table}<text:p>a</text:p>")), seule("a"));
}

#[test]
fn the_search_reads_the_first_twenty_sheets_once_each() {
    let b = Banc::new();
    let noms: Vec<String> = (1..=21).map(|n| format!("F{n}")).collect();
    let ligne = r#"<row r="1"><c r="A1"><v>7</v></c><c r="C1"><v>8</v></c></row>"#;
    let feuilles: Vec<(&str, &str)> = noms.iter().map(|n| (n.as_str(), ligne)).collect();
    b.poser("a.xlsx", xlsx(&feuilles, &[]));
    b.poser("b.xlsx", xlsx(&feuilles[..2], &[]));
    let lues = |chemin: &str| {
        let v = Voulu {
            chemin: chemin.into(),
            version: None,
            cote: Default::default(),
        };
        b.code.feuilles_en_texte(&v).unwrap()
    };
    let attendues = |n: usize| -> Vec<(String, String)> {
        let f = noms.iter().take(n);
        f.map(|n| (n.clone(), "7 | 8".into())).collect()
    };
    assert_eq!(lues("a.xlsx"), attendues(20));
    assert_eq!(lues("b.xlsx"), attendues(2));
}
