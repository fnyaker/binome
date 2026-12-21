//! Les fichiers liés aux cartes (voir `docs/cartes.md`, § 14) : chemins vus
//! d'une carte (relatifs au dossier de travail, ou `/dossiers/<nom>/…`),
//! motifs du manifeste (`fichiers`, `fichiersEcrits`) et leur traduction en
//! expression régulière, noms des fichiers déposés. Rien ici ne touche au
//! disque : le moteur vérifie ensuite le vrai chemin (`canonicalize`).

use regex::Regex;
use serde_json::Value;

/// Longueur maximale d'un chemin ou d'un motif.
pub const MAX_CHEMIN: usize = 1000;
/// Au plus 50 motifs dans `fichiers`, et autant dans `fichiersEcrits`.
pub const MAX_MOTIFS: usize = 50;
/// Longueur maximale du nom d'un fichier déposé.
pub const MAX_NOM: usize = 120;
/// Noms essayés pour un fichier déposé : « photo.png », puis « photo (2).png »…
pub const MAX_CANDIDATS: usize = 999;
/// Le NUL qui fait un binaire est cherché dans les 8 premiers Kio.
pub const DEBUT_TEXTE: usize = 8192;
/// Longueur maximale du dossier des fichiers déposés.
const MAX_DOSSIER_DEPOT: usize = 200;
/// Une extension plus longue est coupée avec le nom.
const MAX_EXTENSION: usize = 16;
/// Au plus 240 octets par nom déposé : les systèmes de fichiers en
/// permettent 255, « (999) » compris.
pub const MAX_OCTETS: usize = 240;

/// Où se trouve un fichier : le dossier de travail, ou un dossier
/// supplémentaire (son nom).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Racine {
    Travail,
    Dossier(String),
}

impl Racine {
    /// Le début d'un chemin dans cette racine : rien, ou `/dossiers/<nom>/`.
    pub fn prefixe(&self) -> String {
        match self {
            Racine::Travail => String::new(),
            Racine::Dossier(nom) => format!("/dossiers/{nom}/"),
        }
    }
}

/// Un chemin vu d'une carte, vérifié sans le disque : sa racine et son
/// chemin dans la racine (des noms séparés par `/`, sans `.` ni `..`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Chemin {
    pub racine: Racine,
    pub relatif: String,
}

/// Ce qu'on lit : un chemin ou un motif (pour les messages).
#[derive(Clone, Copy)]
enum Sorte {
    Chemin,
    Motif,
}

impl Sorte {
    fn nom(self) -> (&'static str, &'static str) {
        match self {
            Sorte::Chemin => ("Chemin", "chemin"),
            Sorte::Motif => ("Motif", "motif"),
        }
    }
}

/// Découpe un chemin ou un motif : `/projet/…` et un chemin relatif sont
/// dans le dossier de travail, `/dossiers/<nom>/…` dans un dossier
/// supplémentaire ; rien d'autre. `.` et les `/` répétés sont retirés, `..`
/// est refusé.
fn decouper(brut: &str, sorte: Sorte) -> Result<(Racine, Vec<String>), String> {
    let (majuscule, nom) = sorte.nom();
    let t = brut.trim();
    if t.chars().count() > MAX_CHEMIN {
        return Err(format!(
            "{majuscule} trop long : {MAX_CHEMIN} caractères au plus."
        ));
    }
    if t.chars().any(char::is_control) {
        return Err(format!("Caractère de contrôle refusé dans « {t} »."));
    }
    if t.contains('\\') {
        return Err(format!("Écris les chemins avec des / : « {t} »."));
    }
    let morceaux: Vec<&str> = t
        .split('/')
        .filter(|m| !m.is_empty() && *m != ".")
        .collect();
    if morceaux.contains(&"..") {
        return Err(format!("« .. » est refusé dans un {nom} : « {t} »."));
    }
    let hors = || {
        format!(
            "{majuscule} hors du dossier de travail et des dossiers supplémentaires : « {t} ». Écris-le relatif au dossier de travail, ou /dossiers/<nom>/…."
        )
    };
    let (racine, reste) = if !t.starts_with('/') {
        (Racine::Travail, &morceaux[..])
    } else {
        match morceaux.as_slice() {
            ["projet", reste @ ..] => (Racine::Travail, reste),
            ["dossiers", dossier, reste @ ..] => (Racine::Dossier(dossier.to_string()), reste),
            _ => return Err(hors()),
        }
    };
    if reste.is_empty() {
        return Err(format!("{majuscule} vide."));
    }
    Ok((racine, reste.iter().map(|m| m.to_string()).collect()))
}

impl Chemin {
    pub fn lire(brut: &str) -> Result<Chemin, String> {
        let (racine, morceaux) = decouper(brut, Sorte::Chemin)?;
        Ok(Chemin {
            racine,
            relatif: morceaux.join("/"),
        })
    }

    /// Le chemin tel qu'une carte l'écrit : `meca/a.step`, `/dossiers/Docs/a.md`.
    pub fn texte(&self) -> String {
        format!("{}{}", self.racine.prefixe(), self.relatif)
    }
}

/// Un motif du manifeste : `*` (dans un nom), `?` (un caractère), `**` (des
/// dossiers, seul entre deux `/`) et `{a,b}` (un choix, sans imbrication).
#[derive(Debug, Clone)]
pub struct Motif {
    racine: Racine,
    morceaux: Vec<String>,
    texte: String,
    expression: String,
    re: Regex,
}

impl PartialEq for Motif {
    fn eq(&self, autre: &Motif) -> bool {
        self.texte == autre.texte
    }
}

impl Eq for Motif {}

/// Un caractère littéral dans une expression régulière, écrit pour qu'elle
/// dise la même chose en Rust et en JavaScript (`RegExp` sans drapeau).
fn echapper(c: char, out: &mut String) {
    if "\\.+()|[]^$".contains(c) {
        out.push('\\');
    }
    out.push(c);
}

/// Un nom du motif (entre deux `/`) en expression régulière.
fn traduire(morceau: &str, texte: &str) -> Result<String, String> {
    let mut out = String::new();
    let mut choix = false;
    for c in morceau.chars() {
        match c {
            '*' => out.push_str("[^/]*"),
            '?' => out.push_str("[^/]"),
            '{' if choix => {
                return Err(format!(
                    "Accolades imbriquées refusées dans le motif « {texte} »."
                ));
            }
            '{' => {
                choix = true;
                out.push_str("(?:");
            }
            '}' if !choix => {
                return Err(format!(
                    "Accolade fermante seule dans le motif « {texte} »."
                ));
            }
            '}' => {
                choix = false;
                out.push(')');
            }
            ',' if choix => out.push('|'),
            c => echapper(c, &mut out),
        }
    }
    if choix {
        return Err(format!("Accolade non fermée dans le motif « {texte} »."));
    }
    Ok(out)
}

/// Un nom du motif qui n'est pas littéral.
fn joker(morceau: &str) -> bool {
    morceau.contains(['*', '?', '{'])
}

impl Motif {
    pub fn lire(brut: &str) -> Result<Motif, String> {
        let (racine, morceaux) = decouper(brut, Sorte::Motif)?;
        let texte = format!("{}{}", racine.prefixe(), morceaux.join("/"));
        let mut expression = String::from("^");
        for c in racine.prefixe().chars() {
            echapper(c, &mut expression);
        }
        let dernier = morceaux.len() - 1;
        for (i, m) in morceaux.iter().enumerate() {
            if m == "**" {
                expression.push_str(if i == dernier { ".*" } else { "(?:[^/]+/)*" });
                continue;
            }
            if m.contains("**") {
                return Err(format!("« ** » doit être seul entre deux / : « {texte} »."));
            }
            expression.push_str(&traduire(m, &texte)?);
            if i != dernier {
                expression.push('/');
            }
        }
        expression.push('$');
        let re = Regex::new(&expression).map_err(|e| format!("Motif invalide : {e}"))?;
        Ok(Motif {
            racine,
            morceaux,
            texte,
            expression,
            re,
        })
    }

    /// Le motif normalisé : `meca/**/*.step`, `/dossiers/Docs/*.md`.
    pub fn texte(&self) -> &str {
        &self.texte
    }

    /// L'expression régulière du chemin entier (`^…$`), pour la carte.
    pub fn expression(&self) -> &str {
        &self.expression
    }

    pub fn correspond(&self, chemin: &Chemin) -> bool {
        self.re.is_match(&chemin.texte())
    }

    pub fn racine(&self) -> &Racine {
        &self.racine
    }

    /// Le premier nom qui n'est pas littéral (le dernier nom sinon).
    fn premier_joker(&self) -> usize {
        self.morceaux
            .iter()
            .position(|m| joker(m))
            .unwrap_or(self.morceaux.len() - 1)
    }

    /// Le dossier où chercher (et surveiller) ce que le motif désigne, dans
    /// sa racine : les noms littéraux du début (`meca` pour `meca/**/*.step`).
    pub fn base(&self) -> String {
        self.morceaux[..self.premier_joker()].join("/")
    }

    /// Le motif descend-il sous sa base ?
    pub fn recursif(&self) -> bool {
        let reste = &self.morceaux[self.premier_joker()..];
        reste.len() > 1 || reste.iter().any(|m| m == "**")
    }
}

/// Les motifs d'une clé du manifeste (`fichiers`, `fichiersEcrits`) :
/// vérifiés, normalisés, doublons retirés, 50 au plus.
pub fn lire_motifs(cle: &str, v: &Value) -> Result<Vec<Motif>, String> {
    let erreur = || format!("manifeste.{cle} doit être une liste de motifs.");
    let liste = v.as_array().ok_or_else(erreur)?;
    let mut out: Vec<Motif> = Vec::new();
    for item in liste {
        let texte = item.as_str().ok_or_else(erreur)?;
        let m = Motif::lire(texte).map_err(|e| format!("manifeste.{cle} : {e}"))?;
        if !out.contains(&m) {
            out.push(m);
        }
    }
    if out.len() > MAX_MOTIFS {
        return Err(format!("manifeste.{cle} : {MAX_MOTIFS} motifs au plus."));
    }
    Ok(out)
}

/// Le nom d'un fichier déposé, sans dossier, caractère de contrôle, point au
/// début ni caractère des motifs (`*?{}` deviennent `_`), 120 caractères au
/// plus (l'extension est gardée) ; « fichier » s'il ne reste rien.
pub fn nettoyer_nom(brut: &str) -> String {
    let dernier = brut.rsplit(['/', '\\']).next().unwrap_or_default();
    let propre: String = dernier
        .chars()
        .filter(|c| !c.is_control())
        .map(|c| if "*?{}".contains(c) { '_' } else { c })
        .collect();
    let nom = propre.trim().trim_start_matches('.').trim();
    if nom.is_empty() {
        return "fichier".into();
    }
    // Les `n` premiers caractères de `t`, en `octets` au plus : un nom court
    // reste tel quel, un long est coupé en gardant son extension.
    let couper = |t: &str, n: usize, octets: usize| {
        let fin = t
            .char_indices()
            .take(n)
            .map(|(i, c)| i + c.len_utf8())
            .take_while(|&f| f <= octets)
            .last()
            .unwrap_or(0);
        t[..fin].to_string()
    };
    match nom.rsplit_once('.') {
        Some((tige, ext)) if ext.chars().count() < MAX_EXTENSION => {
            let garde = MAX_NOM - ext.chars().count() - 1;
            format!("{}.{ext}", couper(tige, garde, MAX_OCTETS - ext.len() - 1))
        }
        _ => couper(nom, MAX_NOM, MAX_OCTETS),
    }
}

/// Les noms à essayer, dans l'ordre : `photo.png`, `photo (2).png`… jusqu'à
/// `photo (999).png`.
pub fn candidats(nom: &str) -> impl Iterator<Item = String> + use<> {
    let (tige, ext) = match nom.rsplit_once('.') {
        Some((t, e)) if !t.is_empty() => (t.to_string(), format!(".{e}")),
        _ => (nom.to_string(), String::new()),
    };
    std::iter::once(nom.to_string())
        .chain((2..=MAX_CANDIDATS).map(move |n| format!("{tige} ({n}){ext}")))
}

/// Du texte : de l'UTF-8 (un début coupé au milieu d'un caractère compte),
/// sans NUL dans les 8 premiers Kio.
pub fn est_texte(octets: &[u8]) -> bool {
    let debut = &octets[..octets.len().min(DEBUT_TEXTE)];
    if debut.contains(&0) {
        return false;
    }
    match std::str::from_utf8(octets) {
        Ok(_) => true,
        Err(e) => e.error_len().is_none(),
    }
}

/// Les extensions d'une image qu'une carte affiche avec `<img>`.
const IMAGES: [&str; 9] = [
    "png", "jpg", "jpeg", "gif", "webp", "svg", "avif", "bmp", "ico",
];

pub fn est_image(nom: &str) -> bool {
    nom.rsplit_once('.')
        .is_some_and(|(_, ext)| IMAGES.contains(&ext.to_lowercase().as_str()))
}

/// Une taille en mots : `512 o`, `1,5 Kio`, `3,2 Mio`.
pub fn taille_lisible(octets: u64) -> String {
    let unites = [
        (1u64 << 40, "Tio"),
        (1 << 30, "Gio"),
        (1 << 20, "Mio"),
        (1 << 10, "Kio"),
    ];
    match unites.into_iter().find(|(d, _)| octets >= *d) {
        Some((d, unite)) => {
            let valeur = format!("{:.1}", octets as f64 / d as f64);
            format!("{} {unite}", valeur.replace('.', ","))
        }
        None => format!("{octets} o"),
    }
}

/// Le dossier des fichiers déposés (réglage `dropFolder`) : relatif au
/// dossier de travail, sans `..`, ni dossier caché, ni `\`, 200 caractères
/// au plus.
pub fn verifier_dossier_depot(dossier: &str) -> Result<(), String> {
    let ok = !dossier.trim().is_empty()
        && dossier.chars().count() <= MAX_DOSSIER_DEPOT
        && !dossier.contains('\\')
        && dossier.split('/').all(|m| {
            !m.trim().is_empty() && !m.starts_with('.') && !m.chars().any(char::is_control)
        });
    if ok {
        return Ok(());
    }
    Err(format!(
        "le dossier des fichiers déposés doit être un chemin relatif au dossier de travail, sans « .. » ni dossier caché (« {dossier} »)"
    ))
}

#[cfg(test)]
mod tests;
