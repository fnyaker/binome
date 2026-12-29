//! Ce qui, d'après ses seuls mots, est un texte à lire.

/// Des mots courts du français, qui font d'une suite de mots une phrase.
const COURANTS: &str = " le la les l un une des du de d au aux et ou où en à est sont dans sur sous par pour sans avec ne pas \
    plus ce cet cette ces se sa son ses ton ta tes toi tu il elle que qui quoi si tout tous toute toutes rien aucun aucune \
    non oui depuis chez entre vers autre autres jamais nouveau nouvelle moins ";

/// Les mots de Binome : deux à la suite font un texte, un seul aussi avec sa
/// majuscule.
const MAISON: &str = " adresse agent agents ancien ancienne anciennes anciens appareil attendu attendue automatique \
    automatiques canevas carte cartes compte dossier fichier fichiers femme flux gestes hauteur homme humain illisible \
    illisibles impossible inconnu inconnue indisponible introuvable invalide largeur manquant manquante principal projet \
    projets recette recettes sauvegarde sauvegardes tournoi vide ";

/// Un nom qu'une valeur précise : « ligne {n} ».
const PRECISES: &str = " ligne lignes colonne bloc page carte fichier flux agent sous-agent étape ";

/// Les débuts d'une requête SQL.
const SQL: &str =
    " SELECT INSERT UPDATE DELETE CREATE ALTER DROP PRAGMA WITH BEGIN REPLACE ATTACH VACUUM ";

fn liste(mots: &str, mot: &str) -> bool {
    !mot.is_empty() && mots.split_whitespace().any(|m| m == mot)
}

pub fn lettres(t: &str) -> usize {
    t.chars().filter(|c| c.is_alphabetic()).count()
}

/// Le texte, une espace à la place de chaque valeur, la précision en moins.
fn sans_valeurs(t: &str) -> String {
    let t = t.split("||").next().unwrap_or_default();
    let mut sortie = String::new();
    let mut reste = t;
    while let Some(i) = reste.find('{') {
        sortie.push_str(&reste[..i]);
        let suite = &reste[i + 1..];
        let fin = suite
            .find(|c: char| !(c.is_alphanumeric() || c == '_'))
            .filter(|&f| suite[f..].starts_with('}'));
        match fin {
            Some(f) => {
                sortie.push(' ');
                reste = &suite[f + 1..];
            }
            None => {
                sortie.push('{');
                reste = suite;
            }
        }
    }
    sortie + reste
}

/// Une lettre que l'anglais et les mots de la machine n'ont pas.
fn francaise(c: char) -> bool {
    matches!(c, 'à'..='ö' | 'ø'..='ÿ' | 'À'..='Ö' | 'Ø'..='ß' | 'œ' | 'Œ' | '«' | '»' | '’')
}

/// Vrai pour ce qui est écrit pour la machine, où que ce soit.
pub fn est_machine(cle: &str) -> bool {
    let propre = sans_valeurs(cle);
    let t = propre.trim();
    let debut = t.split_whitespace().next().unwrap_or_default();
    if !t.contains(char::is_whitespace) {
        // Une adresse, un chemin, un nom de fichier, un identifiant.
        let point = t.trim_end_matches(['.', '…']);
        if t.contains("://") || t.contains('/') || t.contains(['_', '=', '\\']) {
            return true;
        }
        if point.rsplit_once('.').is_some_and(|(_, ext)| {
            !ext.is_empty() && ext.chars().all(|c| c.is_ascii_alphanumeric())
        }) {
            return true;
        }
    }
    let script = t.starts_with("function") || (t.starts_with('(') && t.contains("=> {"));
    script
        || t.ends_with(" blob:")
        || t.contains("= ?")
        || liste(SQL, debut)
        || t.starts_with("#!")
        || t.contains("charset=")
        || (t.starts_with('<')
            && t[1..].starts_with(|c: char| c.is_ascii_alphabetic() || "!/?".contains(c)))
}

/// Vrai si un mot, à côté d'autres textes, en est un aussi.
pub fn est_mot(cle: &str) -> bool {
    lettres(&sans_valeurs(cle)) >= 2 && !est_machine(cle)
}

/// Vrai si une chaîne a l'air écrite pour être lue.
pub fn est_texte(cle: &str) -> bool {
    if !est_mot(cle) {
        return false;
    }
    let propre = sans_valeurs(cle);
    let t = propre.trim();
    if t.contains(francaise) {
        return true;
    }
    // « titre : … », « l'instant », « {n} lignes », « ligne {n} ».
    let car: Vec<char> = t.chars().collect();
    for i in 1..car.len() {
        let lettre = |j: usize| car.get(j).is_some_and(|c| c.is_alphabetic());
        if car[i] == ':' && car[i - 1] == ' ' && i >= 2 && lettre(i - 2) {
            return true;
        }
        let elidee = i < 3 || !lettre(i - 2) || (i >= 2 && car[i - 1] == 'u' && car[i - 2] == 'q');
        if car[i] == '\'' && lettre(i - 1) && lettre(i + 1) && lettre(i + 2) && elidee {
            return true;
        }
    }
    let premier = |s: &str| {
        s.split(|c: char| !(c.is_alphabetic() || c == '-'))
            .next()
            .unwrap_or_default()
            .to_lowercase()
    };
    if let Some(i) = cle.find('{')
        && liste(PRECISES, premier(cle).as_str())
        && cle[..i].ends_with(' ')
    {
        return true;
    }
    if cle.starts_with('{')
        && let Some((_, suite)) = cle.split_once("} ")
        && suite.starts_with(|c: char| c.is_lowercase())
        && premier(suite).chars().count() >= 4
    {
        return true;
    }
    let mots: Vec<&str> = t
        .split(|c: char| c.is_whitespace() || c == '\'')
        .map(|m| {
            m.trim_start_matches('(')
                .trim_end_matches([')', '.', ',', ';', ':', '!', '?', '…'])
        })
        .filter(|m| !m.is_empty() && m.chars().all(char::is_alphabetic))
        .collect();
    let connus = |l: &str| mots.iter().filter(|m| liste(l, &m.to_lowercase())).count();
    let majuscule = t.starts_with(char::is_uppercase);
    let maison = connus(MAISON);
    if mots.len() < 2 {
        return maison == 1 && majuscule && mots[0] == t;
    }
    let phrase =
        majuscule && t.ends_with(['.', '!', '?']) && mots.len() == t.split_whitespace().count();
    phrase || connus(COURANTS) > 0 || maison > 1 || (maison > 0 && majuscule)
}

/// Une phrase, ou des lignes entières : elle se traduit seule, même collée à
/// d'autres.
pub fn phrase_entiere(cle: &str) -> bool {
    let t = cle.trim();
    let debut = t.trim_start_matches(['-', '#', '*', ' ', '(', '[', '«', '"', '\u{a0}', '…']);
    debut.starts_with(|c: char| c.is_uppercase() || c == '{' || c.is_ascii_digit())
        && t.ends_with(['.', '!', '?', ':', '…', ')', ']', '»', '"'])
}

/// Un bout de phrase, à coller à un autre : « , créé », « au moins  ».
pub fn est_bout(cle: &str) -> bool {
    let bord = cle.starts_with([' ', '\u{a0}', ',', ';', '.', ')'])
        || cle.ends_with([' ', '\u{a0}', '(', '«']);
    bord && !(phrase_entiere(cle) && !cle.starts_with([',', ';', '.', ')']))
}

/// « fichier{s} », « {mot}s » : une marque d'accord collée au mot.
pub fn accord_colle(cle: &str) -> bool {
    let mut avant = 0;
    let mut dedans = false;
    let mut ferme = false;
    for c in cle.chars() {
        match c {
            '{' => {
                if avant >= 2 {
                    return true;
                }
                dedans = true;
            }
            '}' if dedans => {
                dedans = false;
                ferme = true;
                avant = 0;
                continue;
            }
            _ if dedans => {}
            c if c.is_alphabetic() => {
                if ferme {
                    return true;
                }
                avant += 1;
            }
            _ => avant = 0,
        }
        ferme = false;
    }
    false
}
