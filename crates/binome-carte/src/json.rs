//! Un JSON court, sans dépendance : ce que la page et le module s'échangent.

use std::fmt;
use std::ops::Index;

/// Une valeur JSON. Les clés d'un objet gardent leur ordre.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum Json {
    #[default]
    Rien,
    Bool(bool),
    Nombre(f64),
    Texte(String),
    Liste(Vec<Json>),
    Objet(Vec<(String, Json)>),
}

/// Au-delà, un texte imbriqué est refusé plutôt que d'épuiser la pile.
const PROFONDEUR: usize = 100;

static RIEN: Json = Json::Rien;

impl Json {
    /// Lit un texte JSON.
    pub fn lire(texte: &str) -> Result<Json, String> {
        let mut l = Lecteur { texte, a: 0 };
        let v = l.valeur(0)?;
        l.blancs();
        if l.a < texte.len() {
            return Err(l.faute("rien d'autre"));
        }
        Ok(v)
    }

    pub fn est_rien(&self) -> bool {
        *self == Json::Rien
    }

    pub fn nombre(&self) -> Option<f64> {
        match self {
            Json::Nombre(n) => Some(*n),
            _ => None,
        }
    }

    pub fn vrai(&self) -> bool {
        *self == Json::Bool(true)
    }

    pub fn texte(&self) -> Option<&str> {
        match self {
            Json::Texte(t) => Some(t),
            _ => None,
        }
    }

    /// Les éléments d'une liste ; aucun pour une autre valeur.
    pub fn liste(&self) -> &[Json] {
        match self {
            Json::Liste(l) => l,
            _ => &[],
        }
    }

    /// Les nombres d'une liste ; ce qui n'en est pas un est sauté.
    pub fn nombres(&self) -> Vec<f64> {
        self.liste().iter().filter_map(Json::nombre).collect()
    }

    /// Les clés et les valeurs d'un objet.
    pub fn champs(&self) -> &[(String, Json)] {
        match self {
            Json::Objet(o) => o,
            _ => &[],
        }
    }
}

/// `valeur["cle"]` ; `Json::Rien` si elle manque.
impl Index<&str> for Json {
    type Output = Json;
    fn index(&self, cle: &str) -> &Json {
        let champ = self.champs().iter().rev().find(|(c, _)| c == cle);
        champ.map_or(&RIEN, |(_, v)| v)
    }
}

/// `valeur[2]` ; `Json::Rien` au-delà de la fin.
impl Index<usize> for Json {
    type Output = Json;
    fn index(&self, rang: usize) -> &Json {
        self.liste().get(rang).unwrap_or(&RIEN)
    }
}

impl fmt::Display for Json {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Json::Rien => f.write_str("null"),
            Json::Bool(b) => write!(f, "{b}"),
            // JSON ne connaît ni l'infini ni NaN.
            Json::Nombre(n) if !n.is_finite() => f.write_str("null"),
            Json::Nombre(n) => write!(f, "{n}"),
            Json::Texte(t) => ecrire_texte(f, t),
            Json::Liste(l) => {
                f.write_str("[")?;
                for (i, v) in l.iter().enumerate() {
                    write!(f, "{}{v}", if i == 0 { "" } else { "," })?;
                }
                f.write_str("]")
            }
            Json::Objet(o) => {
                f.write_str("{")?;
                for (i, (c, v)) in o.iter().enumerate() {
                    f.write_str(if i == 0 { "" } else { "," })?;
                    ecrire_texte(f, c)?;
                    write!(f, ":{v}")?;
                }
                f.write_str("}")
            }
        }
    }
}

fn ecrire_texte(f: &mut fmt::Formatter<'_>, texte: &str) -> fmt::Result {
    f.write_str("\"")?;
    for c in texte.chars() {
        match c {
            '"' => f.write_str("\\\"")?,
            '\\' => f.write_str("\\\\")?,
            '\n' => f.write_str("\\n")?,
            c if c < ' ' => write!(f, "\\u{:04x}", c as u32)?,
            c => write!(f, "{c}")?,
        }
    }
    f.write_str("\"")
}

struct Lecteur<'a> {
    texte: &'a str,
    /// L'octet où l'on est, toujours entre deux caractères.
    a: usize,
}

impl Lecteur<'_> {
    fn reste(&self) -> &str {
        &self.texte[self.a..]
    }

    fn faute(&self, attendu: &str) -> String {
        format!("JSON invalide à l'octet {} : {attendu} attendu", self.a)
    }

    fn blancs(&mut self) {
        let reste = self.reste();
        let utile = reste.trim_start_matches([' ', '\t', '\r', '\n']);
        self.a += reste.len() - utile.len();
    }

    /// Passe `mot` s'il vient maintenant.
    fn passe(&mut self, mot: &str) -> bool {
        let oui = self.reste().starts_with(mot);
        if oui {
            self.a += mot.len();
        }
        oui
    }

    fn valeur(&mut self, profondeur: usize) -> Result<Json, String> {
        if profondeur > PROFONDEUR {
            return Err(self.faute("moins de niveaux"));
        }
        self.blancs();
        for (mot, v) in [
            ("null", Json::Rien),
            ("true", Json::Bool(true)),
            ("false", Json::Bool(false)),
        ] {
            if self.passe(mot) {
                return Ok(v);
            }
        }
        if self.passe("[") {
            return self
                .suite("]", |l| l.valeur(profondeur + 1))
                .map(Json::Liste);
        }
        if self.passe("{") {
            return self
                .suite("}", |l| {
                    l.blancs();
                    let cle = l.chaine()?;
                    l.blancs();
                    if !l.passe(":") {
                        return Err(l.faute("« : »"));
                    }
                    Ok((cle, l.valeur(profondeur + 1)?))
                })
                .map(Json::Objet);
        }
        if self.reste().starts_with('"') {
            return self.chaine().map(Json::Texte);
        }
        let reste = self.reste();
        let fin = reste
            .find(|c: char| !matches!(c, '0'..='9' | '+' | '-' | '.' | 'e' | 'E'))
            .unwrap_or(reste.len());
        match reste[..fin].parse() {
            Ok(n) => {
                self.a += fin;
                Ok(Json::Nombre(n))
            }
            Err(_) => Err(self.faute("une valeur")),
        }
    }

    /// Des éléments séparés par des virgules, jusqu'à `fin`.
    fn suite<T>(
        &mut self,
        fin: &str,
        mut element: impl FnMut(&mut Self) -> Result<T, String>,
    ) -> Result<Vec<T>, String> {
        let mut out = Vec::new();
        self.blancs();
        if self.passe(fin) {
            return Ok(out);
        }
        loop {
            out.push(element(self)?);
            self.blancs();
            if self.passe(fin) {
                return Ok(out);
            }
            if !self.passe(",") {
                return Err(self.faute(&format!("« , » ou « {fin} »")));
            }
        }
    }

    fn chaine(&mut self) -> Result<String, String> {
        if !self.passe("\"") {
            return Err(self.faute("un texte"));
        }
        let mut out = String::new();
        // Chaque tour passe un octet au moins : la boucle finit toujours.
        for _ in self.a..self.texte.len() {
            let reste = self.reste();
            let Some(fin) = reste.find(['"', '\\']) else {
                break;
            };
            out.push_str(&reste[..fin]);
            self.a += fin;
            if self.passe("\"") {
                return Ok(out);
            }
            self.a += 1;
            let c = self.reste().chars().next().unwrap_or(' ');
            let vaut = match c {
                '"' | '\\' | '/' => c,
                'n' => '\n',
                't' => '\t',
                'r' => '\r',
                'b' => '\u{8}',
                'f' => '\u{c}',
                'u' => {
                    self.a += 1;
                    out.push(self.unicode()?);
                    continue;
                }
                _ => return Err(self.faute("un échappement connu")),
            };
            self.a += 1;
            out.push(vaut);
        }
        Err(self.faute("la fin du texte"))
    }

    /// Après `\u` : quatre chiffres, ou deux fois quatre pour un caractère
    /// hors du plan de base.
    fn unicode(&mut self) -> Result<char, String> {
        let haut = self.quatre()?;
        if !(0xd800..0xdc00).contains(&haut) {
            return char::from_u32(haut).ok_or_else(|| self.faute("un caractère"));
        }
        let bas = if self.passe("\\u") { self.quatre()? } else { 0 };
        if !(0xdc00..0xe000).contains(&bas) {
            return Err(self.faute("la fin du caractère"));
        }
        let code = 0x10000 + ((haut - 0xd800) << 10) + (bas - 0xdc00);
        char::from_u32(code).ok_or_else(|| self.faute("un caractère"))
    }

    fn quatre(&mut self) -> Result<u32, String> {
        let n = self
            .reste()
            .get(..4)
            .filter(|h| h.bytes().all(|b| b.is_ascii_hexdigit()))
            .and_then(|h| u32::from_str_radix(h, 16).ok())
            .ok_or_else(|| self.faute("quatre chiffres hexadécimaux"))?;
        self.a += 4;
        Ok(n)
    }
}

macro_rules! depuis_nombre {
    ($($t:ty),*) => {$(
        impl From<$t> for Json {
            fn from(n: $t) -> Json {
                Json::Nombre(n as f64)
            }
        }
    )*};
}
depuis_nombre!(f64, f32, i32, u32, i64, u64, usize);

impl From<()> for Json {
    // `Json::Rien` est la valeur par défaut : le mutant rend la même chose.
    #[cfg_attr(any(), mutants::skip)]
    fn from((): ()) -> Json {
        Json::Rien
    }
}

impl From<bool> for Json {
    fn from(b: bool) -> Json {
        Json::Bool(b)
    }
}

impl From<&str> for Json {
    fn from(t: &str) -> Json {
        Json::Texte(t.into())
    }
}

impl From<String> for Json {
    fn from(t: String) -> Json {
        Json::Texte(t)
    }
}

impl<T: Into<Json>> From<Vec<T>> for Json {
    fn from(l: Vec<T>) -> Json {
        Json::Liste(l.into_iter().map(Into::into).collect())
    }
}

impl<T: Into<Json>> From<Option<T>> for Json {
    fn from(v: Option<T>) -> Json {
        v.map_or(Json::Rien, Into::into)
    }
}

/// `objet! { "x" => 1.0, "nom" => "essai" }` : un objet JSON.
#[macro_export]
macro_rules! objet {
    ($($cle:expr => $valeur:expr),* $(,)?) => {
        $crate::Json::Objet(vec![$(($cle.to_string(), $crate::Json::from($valeur))),*])
    };
}
