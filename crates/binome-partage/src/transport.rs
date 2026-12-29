//! Faire passer un fil d'une machine à l'autre par un flux d'octets : un
//! en-tête qui dit où en est le fil, puis un paquet Git avec seulement ce qui
//! manque à l'autre bout.

use std::io::{BufRead, BufReader, Read, Write};

use binome_langue::tr;

use super::*;

const ENTETE: &str = "binome-partage 1";
/// Ce qui voyage ; le reste ne vaut que sur une machine.
const VOYAGENT: [Role; 4] = [Role::Fil, Role::Secours, Role::Recu, Role::Entre];
/// Une ligne d'en-tête est plus courte que cela.
const MAX_LIGNE: u64 = 200;

/// À qui est ce qui arrive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arrivee {
    /// L'autre machine a la suite du fil.
    Suite,
    /// L'autre machine a été arrêtée de force, et le fil a repris ici : son
    /// état est mis de côté, pour [`Depot::restes`].
    Reste,
}

fn est_id(id: &str) -> bool {
    id.len() == 64 && id.bytes().all(|b| b.is_ascii_hexdigit())
}

fn refuse(quoi: &str) -> Echec {
    Echec::Refuse(quoi.into())
}

impl Depot {
    /// Ce que cette machine a déjà : à donner à l'autre avant
    /// [`Depot::envoyer`].
    pub fn connus(&self) -> Result<Vec<String>, Echec> {
        let t = self.tenir();
        let liste = t.git.ligne(&[
            "for-each-ref",
            "--format=%(objectname)",
            COMMUN,
            "refs/binome",
        ])?;
        let uniques: BTreeSet<&str> = liste.lines().collect();
        Ok(uniques.into_iter().map(String::from).collect())
    }

    /// Écrit dans `vers` l'état d'un fil. `connus` : ce que l'autre machine a
    /// déjà.
    pub fn envoyer(
        &self,
        id: &str,
        connus: &[String],
        vers: &mut (impl Write + ?Sized),
    ) -> Result<(), Echec> {
        verifier_id(id)?;
        let t = self.tenir();
        let mut entete = format!("{ENTETE}\n");
        let mut demande = String::new();
        for role in VOYAGENT {
            if let Some(c) = t.role(id, role)? {
                entete += &format!("{} {c}\n", role.nom());
                demande += &format!("{c}\n");
            }
        }
        if demande.is_empty() {
            return Err(Echec::Inconnu);
        }
        for c in connus.iter().filter(|c| est_id(c)) {
            if t.git.essayer(&["cat-file", "-e", c], b"")?.code == Some(0) {
                demande += &format!("^{c}\n");
            }
        }
        vers.write_all(entete.as_bytes())?;
        vers.write_all(b"\n")?;
        let args = ["pack-objects", "--revs", "--thin", "--stdout", "--quiet"];
        let mut enfant = git::lancer(t.git.commande(&args))?;
        let mut stdin = enfant.stdin.take().expect("un tube");
        let mut stdout = enfant.stdout.take().expect("un tube");
        let copie = std::thread::scope(|s| {
            s.spawn(move || {
                let _ = stdin.write_all(demande.as_bytes());
            });
            std::io::copy(&mut stdout, vers)
        });
        drop(stdout);
        let fin = enfant.wait_with_output()?;
        copie?;
        if !fin.status.success() {
            let dit = String::from_utf8_lossy(&fin.stderr);
            return Err(Echec::Git(dit.trim().to_string()));
        }
        Ok(())
    }

    /// Lit jusqu'à sa fin ce que l'autre machine a envoyé, `max` octets au
    /// plus. Rend l'état arrivé : le même que [`Sauvegarde::commit`] là-bas.
    /// Rien ne change ici tant que tout n'est pas arrivé et vérifié.
    pub fn recevoir(
        &self,
        id: &str,
        arrivee: Arrivee,
        flux: impl Read,
        max: u64,
    ) -> Result<String, Echec> {
        verifier_id(id)?;
        let mut flux = BufReader::new(flux);
        let recus = lire_entete(&mut flux)?;
        let role = |r: Role| recus.iter().find(|(x, _)| *x == r).map(|(_, c)| c.as_str());
        let etat = role(Role::Secours)
            .or(role(Role::Fil))
            .ok_or_else(|| refuse(tr!("aucun état")))?;
        let t = self.tenir();
        let max = format!("--max-input-size={max}");
        let args = ["index-pack", "--stdin", "--fix-thin", "--strict", &max];
        let mut enfant = git::lancer(t.git.commande(&args))?;
        let mut stdin = enfant.stdin.take().expect("un tube");
        let copie = std::io::copy(&mut flux, &mut stdin);
        drop(stdin);
        let fin = enfant.wait_with_output()?;
        if !fin.status.success() {
            let dit = String::from_utf8_lossy(&fin.stderr);
            return Err(Echec::Git(dit.trim().to_string()));
        }
        copie?;
        for (_, c) in &recus {
            // Tout ce dont il dépend est là, et il ne contient rien d'étrange.
            let args = ["rev-list", "--objects", "--quiet", c, "--not", "--all"];
            t.git.faire(&args, b"")?;
            t.arbre(c)?;
        }
        match arrivee {
            Arrivee::Suite => t.noter(id, &VOYAGENT.map(|r| (r, role(r))))?,
            Arrivee::Reste => t.noter(id, &[(Role::Reste, Some(etat))])?,
        }
        Ok(etat.to_string())
    }
}

fn lire_entete(flux: &mut impl BufRead) -> Result<Vec<(Role, String)>, Echec> {
    let mut ligne = || -> Result<String, Echec> {
        let mut l = String::new();
        flux.by_ref().take(MAX_LIGNE).read_line(&mut l)?;
        let coupee = || refuse(tr!("en-tête coupé"));
        l.strip_suffix('\n').map(String::from).ok_or_else(coupee)
    };
    if ligne()? != ENTETE {
        return Err(refuse(tr!("en-tête inconnu")));
    }
    let mut recus = Vec::new();
    // Une ligne par rôle au plus, puis une ligne vide.
    for _ in 0..=VOYAGENT.len() {
        let l = ligne()?;
        if l.is_empty() {
            return Ok(recus);
        }
        let lue = l.split_once(' ').and_then(|(nom, id)| {
            let role = VOYAGENT.into_iter().find(|r| r.nom() == nom)?;
            est_id(id).then(|| (role, id.to_string()))
        });
        recus.push(lue.ok_or_else(|| refuse(tr!("en-tête illisible")))?);
    }
    Err(refuse(tr!("en-tête trop long")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_full_id_is_given_to_git() {
        assert!(est_id(&"0a".repeat(32)));
        for mauvais in [&"0a".repeat(31), &"0a".repeat(33), &"--".repeat(32), "HEAD"] {
            assert!(!est_id(mauvais), "{mauvais}");
        }
    }
}
