//! Lire un classeur (XLSX, XLSM, XLS, ODS) pour la carte Fichier : les noms de
//! ses feuilles, et les valeurs d'une seule. Un petit fichier peut en cacher un
//! énorme (archive piégée, cellules aux deux bouts d'une feuille, un texte cité
//! un million de fois) : tout ce qui se lit est borné avant d'être gardé.

use std::io::{self, BufRead, BufReader, Cursor, Read, Seek, Write};
use std::sync::Mutex;

use axum::http::StatusCode;
use binome_langue::tr;
use calamine::{Data, DataRef, ExcelDateTime, Reader, SheetType, Xls, XlsOptions, Xlsx, XlsxError};
use quick_xml::XmlVersion;
use quick_xml::events::{BytesStart, Event};
use serde::Serialize;
use zip::ZipArchive;

use super::{Echec, introuvable, invalide};

const MIO: u64 = 1024 * 1024;

/// Jusqu'où l'on lit un classeur.
#[derive(Debug, Clone, Copy)]
pub(super) struct Bornes {
    pub(super) lignes: usize,
    pub(super) colonnes: usize,
    /// Tous les textes d'une feuille, en octets.
    pub(super) texte: usize,
    /// Le fichier.
    pub(super) fichier: u64,
    /// Un ancien classeur (XLS), lu d'un bloc.
    pub(super) ancien: u64,
    /// Le XML des feuilles d'une archive, décompressé.
    pub(super) feuilles: u64,
    /// Le reste de son XML (textes partagés, styles…), gardé en mémoire.
    pub(super) reste: u64,
    /// Les cellules d'un ancien classeur, vides comprises.
    pub(super) cellules: usize,
}

pub(super) const BORNES: Bornes = Bornes {
    lignes: 5000,
    colonnes: 200,
    texte: 16 * MIO as usize,
    fichier: 50 * MIO,
    ancien: 20 * MIO,
    feuilles: 512 * MIO,
    reste: 64 * MIO,
    cellules: 8_000_000,
};

/// Plus de feuilles que cela dans un ancien classeur : il est piégé.
const MAX_FEUILLES: usize = 1000;

/// Ce que la carte montre d'un classeur.
#[derive(Debug, Default, PartialEq, Eq, Serialize)]
pub(crate) struct Classeur {
    feuilles: Vec<String>,
    /// Celle dont voici les lignes ; vide : le classeur n'en a pas.
    feuille: String,
    /// La première cellule est A1, et toutes les lignes ont la même longueur.
    lignes: Vec<Vec<String>>,
    /// La feuille a plus que ce qui est ici.
    tronque: bool,
}

impl Classeur {
    /// Les feuilles qui ne sont pas celle-ci.
    pub(super) fn autres(&self) -> Vec<String> {
        let autres = self.feuilles.iter().filter(|f| **f != self.feuille);
        autres.cloned().collect()
    }

    /// Le nom de la feuille et ses lignes, une par ligne de texte ; les
    /// cellules vides ne se voient pas.
    pub(super) fn texte(self) -> (String, String) {
        let lignes = self.lignes.iter().filter_map(|l| {
            let pleines: Vec<&str> = l
                .iter()
                .map(|c| c.trim())
                .filter(|c| !c.is_empty())
                .collect();
            (!pleines.is_empty()).then(|| pleines.join(" | "))
        });
        let texte = lignes.collect::<Vec<_>>().join("\n");
        (self.feuille, texte)
    }
}

/// De quoi lire un classeur, du disque ou d'une version.
pub(super) trait Source: Read + Seek {}
impl<T: Read + Seek> Source for T {}

fn trop_gros() -> Echec {
    Echec::Refus(
        StatusCode::PAYLOAD_TOO_LARGE,
        tr!("Ce classeur est trop gros pour s'ouvrir ici : télécharge-le.").into(),
    )
}

fn illisible(e: impl std::fmt::Display) -> Echec {
    invalide(tr!("Classeur illisible : {e}."))
}

fn protege() -> Echec {
    invalide(tr!(
        "Ce classeur est protégé par un mot de passe : Binome ne sait pas l'ouvrir."
    ))
}

fn feuille_inconnue(nom: &str) -> Echec {
    introuvable(tr!("Feuille introuvable : « {nom} »."))
}

/// Un seul classeur à la fois : la mémoire que chacun prend est bornée, leur
/// somme aussi.
static UN_SEUL: Mutex<()> = Mutex::new(());

/// Lit la feuille `voulue` (vide : la première).
pub(super) fn lire(
    mut source: impl Source,
    taille: u64,
    voulue: &str,
    b: &Bornes,
) -> Result<Classeur, Echec> {
    let _seul = UN_SEUL.lock().unwrap_or_else(|e| e.into_inner());
    if taille > b.fichier {
        return Err(trop_gros());
    }
    let mut debut = [0u8; 4];
    source.read_exact(&mut debut).map_err(illisible)?;
    source.rewind()?;
    match &debut {
        b"PK\x03\x04" => {
            let mut archive = ZipArchive::new(BufReader::new(source)).map_err(illisible)?;
            peser(&mut archive, b)?;
            if archive.index_for_name("content.xml").is_some() {
                let xml = archive.by_name("content.xml").map_err(illisible)?;
                return lire_ods(BufReader::new(xml), voulue, b);
            }
            let mut source = archive.into_inner();
            source.rewind()?;
            lire_xlsx(source, voulue, b)
        }
        b"\xD0\xCF\x11\xE0" => {
            if taille > b.ancien {
                return Err(trop_gros());
            }
            let mut octets = Vec::new();
            source.take(b.ancien).read_to_end(&mut octets)?;
            lire_xls(octets, voulue, b)
        }
        _ => Err(illisible(tr!("ce n'est ni un XLSX, ni un XLS, ni un ODS"))),
    }
}

/// Décompresse le XML de l'archive sans le garder : la taille qu'elle annonce
/// peut mentir.
fn peser<R: Read + Seek>(archive: &mut ZipArchive<R>, b: &Bornes) -> Result<(), Echec> {
    let (mut feuilles, mut reste) = (b.feuilles, b.reste);
    for i in 0..archive.len() {
        let entree = archive.by_index(i).map_err(illisible)?;
        let nom = entree.name().map_err(illisible)?.to_lowercase();
        if !nom.ends_with(".xml") && !nom.ends_with(".rels") {
            continue;
        }
        let des_feuilles = nom.contains("worksheets/") || nom == "content.xml";
        let budget = if des_feuilles {
            &mut feuilles
        } else {
            &mut reste
        };
        let lus = io::copy(&mut entree.take(*budget + 1), &mut io::sink()).map_err(illisible)?;
        *budget = budget.checked_sub(lus).ok_or_else(trop_gros)?;
    }
    Ok(())
}

/// Les valeurs d'une feuille, dans leurs bornes.
struct Grille {
    b: Bornes,
    lignes: Vec<Vec<String>>,
    /// La place qui reste aux textes.
    place: usize,
    tronque: bool,
}

impl Grille {
    fn new(b: &Bornes) -> Grille {
        Grille {
            b: *b,
            lignes: Vec::new(),
            place: b.texte,
            tronque: false,
        }
    }

    fn poser(&mut self, ligne: usize, colonne: usize, texte: &str) {
        if texte.is_empty() {
            return;
        }
        if ligne >= self.b.lignes || colonne >= self.b.colonnes || texte.len() > self.place {
            self.tronque = true;
            return;
        }
        self.place -= texte.len();
        if self.lignes.len() <= ligne {
            self.lignes.resize_with(ligne + 1, Vec::new);
        }
        let l = &mut self.lignes[ligne];
        if l.len() <= colonne {
            l.resize_with(colonne + 1, String::new);
        }
        l[colonne] = texte.to_string();
    }

    fn finir(mut self, feuilles: Vec<String>, feuille: String) -> Classeur {
        let largeur = self.lignes.iter().map(Vec::len).max().unwrap_or(0);
        for l in &mut self.lignes {
            l.resize_with(largeur, String::new);
        }
        Classeur {
            feuilles,
            feuille,
            lignes: self.lignes,
            tronque: self.tronque,
        }
    }
}

/// La feuille à lire parmi celles du classeur ; `None` : il n'en a pas.
fn choisir(feuilles: &[String], voulue: &str) -> Result<Option<String>, Echec> {
    if voulue.is_empty() {
        return Ok(feuilles.first().cloned());
    }
    match feuilles.iter().find(|f| *f == voulue) {
        Some(f) => Ok(Some(f.clone())),
        None => Err(feuille_inconnue(voulue)),
    }
}

// ---- Ce qu'une cellule montre ------------------------------------------------

/// Un nombre comme un tableur le garde : quinze chiffres.
fn nombre(n: f64) -> String {
    let arrondi: f64 = format!("{n:.14e}").parse().unwrap_or(n);
    match arrondi.abs() {
        0.0 => "0".into(),
        a if (1e-9..1e15).contains(&a) => arrondi.to_string(),
        _ => format!("{arrondi:e}"),
    }
}

/// Une date (`2026-12-25`, `2026-12-25 14:30`), une heure seule ou une durée.
fn date(d: &ExcelDateTime) -> String {
    let jours = d.as_f64();
    if d.is_duration() {
        let secondes = (jours * 86_400.0).round() as i64;
        let signe = if secondes < 0 { "-" } else { "" };
        let s = secondes.unsigned_abs();
        return format!("{signe}{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60);
    }
    let (an, mois, jour, h, m, s, _) = d.to_ymd_hms_milli();
    let heure = if s == 0 {
        format!("{h:02}:{m:02}")
    } else {
        format!("{h:02}:{m:02}:{s:02}")
    };
    if (0.0..1.0).contains(&jours) {
        return heure;
    }
    let date = format!("{an:04}-{mois:02}-{jour:02}");
    if jours.fract() == 0.0 {
        date
    } else {
        format!("{date} {heure}")
    }
}

/// `2026-12-25T14:30:00` se lit mieux sans le `T`.
fn date_iso(texte: &str) -> String {
    texte.replacen('T', " ", 1)
}

fn vrai_faux(b: bool) -> String {
    if b { "VRAI" } else { "FAUX" }.into()
}

fn valeur(v: &DataRef) -> String {
    match v {
        DataRef::Int(n) => n.to_string(),
        DataRef::Float(n) => nombre(*n),
        DataRef::String(t) => t.clone(),
        DataRef::SharedString(t) => (*t).to_string(),
        DataRef::Bool(b) => vrai_faux(*b),
        DataRef::DateTime(d) => date(d),
        DataRef::DateTimeIso(t) => date_iso(t),
        DataRef::DurationIso(t) => t.clone(),
        DataRef::Error(e) => e.to_string(),
        DataRef::Empty => String::new(),
    }
}

fn valeur_ancienne(v: &Data) -> String {
    match v {
        Data::Int(n) => n.to_string(),
        Data::Float(n) => nombre(*n),
        Data::String(t) => t.clone(),
        Data::Bool(b) => vrai_faux(*b),
        Data::DateTime(d) => date(d),
        Data::DateTimeIso(t) => date_iso(t),
        Data::DurationIso(t) => t.clone(),
        Data::Error(e) => e.to_string(),
        Data::Empty => String::new(),
    }
}

// ---- XLSX, XLSM --------------------------------------------------------------

/// Les feuilles de cellules (pas celles qui ne sont qu'un graphique).
fn feuilles_de(toutes: &[calamine::Sheet]) -> Vec<String> {
    toutes
        .iter()
        .filter(|s| s.typ == SheetType::WorkSheet)
        .map(|s| s.name.clone())
        .collect()
}

fn lire_xlsx(source: impl Source, voulue: &str, b: &Bornes) -> Result<Classeur, Echec> {
    let mut x = Xlsx::new(source).map_err(|e| match e {
        XlsxError::Password => protege(),
        e => illisible(e),
    })?;
    let feuilles = feuilles_de(x.sheets_metadata());
    let mut grille = Grille::new(b);
    let Some(feuille) = choisir(&feuilles, voulue)? else {
        return Ok(grille.finir(feuilles, String::new()));
    };
    // Cellule par cellule : rien d'autre que la grille n'est gardé.
    let mut cellules = x.worksheet_cells_reader(&feuille).map_err(illisible)?;
    while let Some(c) = cellules.next_cell().map_err(illisible)? {
        let (ligne, colonne) = c.get_position();
        grille.poser(ligne as usize, colonne as usize, &valeur(c.get_value()));
        // Les lignes se suivent : il n'y a plus rien à montrer.
        if ligne as usize >= b.lignes {
            break;
        }
    }
    Ok(grille.finir(feuilles, feuille))
}

// ---- XLS -------------------------------------------------------------------------

/// Les enregistrements d'un ancien classeur que l'on regarde ici.
mod biff {
    pub(super) const FORMULE: u16 = 0x0006;
    pub(super) const FEUILLE: u16 = 0x0085;
    pub(super) const TEXTES: u16 = 0x00FC;
    pub(super) const TEXTE_CITE: u16 = 0x00FD;
    pub(super) const SUITE: u16 = 0x003C;
    /// Nom, formule matricielle, formule partagée : une formule écrite une
    /// fois et répétée dans chaque cellule.
    pub(super) const REPETES: [u16; 3] = [0x0018, 0x0221, 0x04BC];
    /// Aucun enregistrement n'a ce numéro : il est laissé de côté.
    pub(super) const RIEN: u16 = 0xFFFF;
}

fn u16_a(o: &[u8], ou: usize) -> Option<usize> {
    let deux = o.get(ou..ou + 2)?;
    Some(usize::from(u16::from_le_bytes([deux[0], deux[1]])))
}

fn u32_a(o: &[u8], ou: usize) -> Option<usize> {
    Some(u16_a(o, ou)? + (u16_a(o, ou + 2)? << 16))
}

/// La longueur, en caractères, de chaque texte de la table partagée, dont voici
/// les morceaux. Un texte coupé reprend dans le morceau suivant, après un octet
/// qui redit comment il est écrit.
fn longueurs(morceaux: &[&[u8]]) -> Option<Vec<usize>> {
    let mut out = Vec::new();
    let mut suite = morceaux.iter();
    let mut ici: &[u8] = suite.next()?.get(8..)?;
    loop {
        if ici.is_empty() {
            match suite.next() {
                Some(m) => ici = m,
                None => return Some(out),
            }
            continue;
        }
        let longueur = u16_a(ici, 0)?;
        let options = *ici.get(2)?;
        ici = &ici[3..];
        let mut apres = 0;
        if options & 8 != 0 {
            apres += 4 * u16_a(ici, 0)?;
            ici = &ici[2..];
        }
        if options & 4 != 0 {
            apres += u32_a(ici, 0)?;
            ici = &ici[4..];
        }
        let (mut reste, mut large) = (longueur, options & 1 != 0);
        loop {
            let pas = if large { 2 } else { 1 };
            let pris = reste.min(ici.len().div_ceil(pas));
            ici = &ici[(pris * pas).min(ici.len())..];
            reste -= pris;
            if reste == 0 {
                break;
            }
            let m = suite.next()?;
            large = m.first()? & 1 != 0;
            ici = &m[1..];
        }
        loop {
            let pris = apres.min(ici.len());
            ici = &ici[pris..];
            apres -= pris;
            if apres == 0 {
                break;
            }
            ici = suite.next()?;
        }
        out.push(longueur);
    }
}

/// Retire du classeur les formules (seules leurs valeurs se montrent), et
/// refuse celui dont les textes, une fois recopiés dans chaque cellule qui les
/// cite, ne tiendraient pas.
fn desamorcer(flux: &mut [u8], b: &Bornes) -> Result<(), Echec> {
    let casse = || illisible(tr!("ses enregistrements sont abîmés"));
    let (mut textes, mut cites, mut feuilles) = (Vec::new(), Vec::new(), 0);
    let (mut ici, mut precedent) = (0, biff::RIEN);
    while let (Some(sorte), Some(taille)) = (u16_a(flux, ici), u16_a(flux, ici + 2)) {
        let sorte = sorte as u16;
        let (debut, fin) = (ici + 4, ici + 4 + taille);
        // La fin est coupée : calamine dira ce qu'il en pense.
        if fin > flux.len() {
            break;
        }
        match sorte {
            biff::FORMULE if taille >= 22 => flux[debut + 20..debut + 22].fill(0),
            s if biff::REPETES.contains(&s) => {
                flux[ici..ici + 2].copy_from_slice(&biff::RIEN.to_le_bytes());
            }
            biff::FEUILLE => feuilles += 1,
            biff::TEXTES => {
                textes.clear();
                textes.push(debut..fin);
            }
            biff::SUITE if precedent == biff::TEXTES => textes.push(debut..fin),
            biff::TEXTE_CITE if taille >= 10 => cites.extend(u32_a(flux, debut + 6)),
            _ => {}
        }
        if sorte != biff::SUITE {
            precedent = sorte;
        }
        // Un enregistrement avance toujours, même vide.
        ici = fin.max(ici + 4);
    }
    if feuilles > MAX_FEUILLES {
        return Err(trop_gros());
    }
    if textes.is_empty() {
        return Ok(());
    }
    let morceaux: Vec<&[u8]> = textes.into_iter().map(|t| &flux[t]).collect();
    let longueurs = longueurs(&morceaux).ok_or_else(casse)?;
    let total: usize = cites.into_iter().filter_map(|i| longueurs.get(i)).sum();
    if total > 4 * b.texte {
        return Err(trop_gros());
    }
    Ok(())
}

fn lire_xls(octets: Vec<u8>, voulue: &str, b: &Bornes) -> Result<Classeur, Echec> {
    let mut fichier = cfb::CompoundFile::open(Cursor::new(octets)).map_err(illisible)?;
    // Un XLSX protégé est rangé, chiffré, dans l'ancien format.
    if fichier.is_stream("EncryptedPackage") {
        return Err(protege());
    }
    let nom = ["Workbook", "Book"]
        .into_iter()
        .find(|n| fichier.is_stream(n));
    let nom = nom.ok_or_else(|| illisible(tr!("ce n'est pas un classeur")))?;
    let mut flux = Vec::new();
    let mut lu = fichier.open_stream(nom).map_err(illisible)?.take(b.ancien);
    lu.read_to_end(&mut flux).map_err(illisible)?;
    drop(fichier);
    desamorcer(&mut flux, b)?;
    // Le classeur sans ses formules, seul dans un fichier neuf.
    let mut neuf = cfb::CompoundFile::create(Cursor::new(Vec::new()))?;
    neuf.create_stream("Workbook")?.write_all(&flux)?;
    drop(flux);
    neuf.flush()?;
    let mut options = XlsOptions::default();
    options.max_cells = b.cellules;
    let x = Xls::new_with_options(neuf.into_inner(), options);
    let mut x = x.map_err(|e| match e {
        calamine::XlsError::Password => protege(),
        calamine::XlsError::CellLimitExceeded { .. } => trop_gros(),
        e => illisible(e),
    })?;
    let feuilles = feuilles_de(x.sheets_metadata());
    let mut grille = Grille::new(b);
    let Some(feuille) = choisir(&feuilles, voulue)? else {
        return Ok(grille.finir(feuilles, String::new()));
    };
    let cellules = x.worksheet_range(&feuille).map_err(illisible)?;
    let (l0, c0) = cellules.start().unwrap_or_default();
    for (ligne, colonne, v) in cellules.used_cells() {
        grille.poser(
            l0 as usize + ligne,
            c0 as usize + colonne,
            &valeur_ancienne(v),
        );
    }
    Ok(grille.finir(feuilles, feuille))
}

// ---- ODS ---------------------------------------------------------------------------

fn attribut(e: &BytesStart, nom: &str) -> Result<Option<String>, Echec> {
    let Some(a) = e.try_get_attribute(nom).map_err(illisible)? else {
        return Ok(None);
    };
    let v = a
        .normalized_value(XmlVersion::Implicit1_0)
        .map_err(illisible)?;
    Ok(Some(v.into_owned()))
}

/// Combien de fois une ligne ou une cellule se répète.
fn repetitions(e: &BytesStart, nom: &str) -> Result<usize, Echec> {
    let n = attribut(e, nom)?.and_then(|v| v.parse().ok());
    Ok(n.unwrap_or(1))
}

/// Une cellule en cours de lecture.
#[derive(Default)]
struct Cellule {
    fois: usize,
    /// Sa valeur, si ce n'est pas un texte.
    valeur: Option<String>,
    texte: String,
    paragraphes: usize,
    /// Dans un paragraphe : ce qui est entre deux n'est que de la mise en page.
    ouvert: bool,
}

impl Cellule {
    fn ouvrir(e: &BytesStart) -> Result<Cellule, Echec> {
        let valeur = if let Some(v) = attribut(e, "office:value")? {
            v.parse().ok().map(nombre)
        } else if let Some(v) = attribut(e, "office:date-value")? {
            Some(date_iso(&v))
        } else {
            attribut(e, "office:boolean-value")?.map(|v| vrai_faux(v == "true"))
        };
        Ok(Cellule {
            fois: repetitions(e, "table:number-columns-repeated")?,
            valeur,
            ..Cellule::default()
        })
    }

    /// Ajoute au texte, sans dépasser `max` octets.
    fn ajouter(&mut self, texte: &str, max: usize) {
        if self.texte.len() + texte.len() <= max {
            self.texte.push_str(texte);
        }
    }
}

/// `content.xml` d'un ODS, lu au fil de l'eau : ses lignes et ses cellules
/// répétées des millions de fois ne prennent pas de place.
fn lire_ods(xml: impl BufRead, voulue: &str, b: &Bornes) -> Result<Classeur, Echec> {
    let mut lecteur = quick_xml::Reader::from_reader(xml);
    lecteur.config_mut().expand_empty_elements = true;
    let mut grille = Grille::new(b);
    let mut feuilles: Vec<String> = Vec::new();
    let mut choisie: Option<String> = None;
    // Dans la feuille choisie ; où l'on en est, et la ligne en cours.
    let mut dedans = false;
    let (mut ligne, mut colonne, mut fois) = (0usize, 0usize, 1usize);
    let mut rangee: Vec<(usize, usize, String)> = Vec::new();
    let mut cellule: Option<Cellule> = None;
    // Une note accrochée à une cellule, une table dans une cellule : combien
    // sont ouvertes. Rien de ce qu'elles contiennent n'est la valeur.
    let mut note = 0usize;
    let mut tampon = Vec::new();
    loop {
        tampon.clear();
        let evenement = lecteur.read_event_into(&mut tampon).map_err(illisible)?;
        if let Event::Eof = evenement {
            break;
        }
        match evenement {
            Event::Start(e) => match (e.name().as_ref(), &mut cellule) {
                ("office:annotation", _) | ("table:table", Some(_)) => note += 1,
                _ if note > 0 => {}
                ("table:table", None) => {
                    let nom = attribut(&e, "table:name")?.unwrap_or_default();
                    dedans = choisie.is_none() && (voulue.is_empty() || nom == voulue);
                    if dedans {
                        choisie = Some(nom.clone());
                    }
                    feuilles.push(nom);
                }
                ("table:table-row", None) => {
                    fois = repetitions(&e, "table:number-rows-repeated")?;
                    colonne = 0;
                }
                ("table:table-cell" | "table:covered-table-cell", None) if dedans => {
                    cellule = Some(Cellule::ouvrir(&e)?);
                }
                ("text:p", Some(c)) => {
                    if c.paragraphes > 0 {
                        c.ajouter("\n", b.texte);
                    }
                    c.paragraphes += 1;
                    c.ouvert = true;
                }
                ("text:s", Some(c)) => {
                    let n = repetitions(&e, "text:c")?.min(1000);
                    c.ajouter(&" ".repeat(n), b.texte);
                }
                ("text:tab", Some(c)) => c.ajouter("\t", b.texte),
                ("text:line-break", Some(c)) => c.ajouter("\n", b.texte),
                _ => {}
            },
            Event::Text(t) => {
                if let Some(c) = cellule.as_mut().filter(|c| note == 0 && c.ouvert) {
                    c.ajouter(&t.xml10_content(), b.texte);
                }
            }
            Event::GeneralRef(r) => {
                if let Some(c) = cellule.as_mut().filter(|c| note == 0 && c.ouvert) {
                    let lettre = r.resolve_char_ref().map_err(illisible)?;
                    let nom = r.as_ref();
                    match (lettre, quick_xml::escape::resolve_xml_entity(nom)) {
                        (Some(l), _) => c.ajouter(l.encode_utf8(&mut [0; 4]), b.texte),
                        (None, Some(t)) => c.ajouter(t, b.texte),
                        (None, None) => {}
                    }
                }
            }
            Event::End(e) => match e.name().as_ref() {
                "office:annotation" | "table:table" if note > 0 => note -= 1,
                _ if note > 0 => {}
                "text:p" => {
                    if let Some(c) = &mut cellule {
                        c.ouvert = false;
                    }
                }
                "table:table-cell" | "table:covered-table-cell" => {
                    let Some(c) = cellule.take() else { continue };
                    let texte = c.valeur.unwrap_or(c.texte);
                    if !texte.is_empty() {
                        if (0..b.colonnes).contains(&colonne) {
                            rangee.push((colonne, c.fois, texte));
                        } else {
                            grille.tronque = true;
                        }
                    }
                    colonne = colonne.saturating_add(c.fois);
                }
                "table:table-row" if dedans => {
                    poser_rangee(&mut grille, ligne, fois, &rangee);
                    rangee.clear();
                    ligne = ligne.saturating_add(fois);
                }
                _ => {}
            },
            _ => {}
        }
    }
    if choisie.is_none() && !voulue.is_empty() {
        return Err(feuille_inconnue(voulue));
    }
    Ok(grille.finir(feuilles, choisie.unwrap_or_default()))
}

/// Pose une ligne `fois` fois à partir de `ligne`, chaque cellule répétée ; une
/// seule de trop suffit à savoir que la feuille en a plus.
fn poser_rangee(g: &mut Grille, ligne: usize, fois: usize, rangee: &[(usize, usize, String)]) {
    if rangee.is_empty() {
        return;
    }
    let (lignes, colonnes) = (g.b.lignes, g.b.colonnes);
    let fin = ligne.saturating_add(fois).min(ligne.max(lignes) + 1);
    for l in ligne..fin {
        for (colonne, n, texte) in rangee {
            let fin = colonne.saturating_add(*n).min(colonne.max(&colonnes) + 1);
            for c in *colonne..fin {
                g.poser(l, c, texte);
            }
        }
    }
}

#[cfg(test)]
mod tests;
