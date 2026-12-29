//! Les tours des agents : une mesure au début, une à la fin, et ce qui a
//! changé entre les deux revient à celui qui l'a fait.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, SystemTime};

use binome_langue::{texte, tr};
use binome_store::versions::{Auteur, Historique, Note, Nouvelle, Trace};
use tokio::task::JoinHandle;

use super::mesure::{self, Regard};
use super::{Code, Echec, Reglages, verrou};

/// Un tour n'attend pas une mesure plus longtemps : elle finit derrière lui.
const ATTENTE: Duration = Duration::from_secs(3);
/// L'horloge des dates de fichiers avance par pas de quelques millisecondes.
const PAS: i64 = 10_000_000;
/// Le titre d'une version, en caractères.
const MAX_TITRE: usize = 80;
pub(super) const DEHORS: &str = texte!("Hors de Binome");

/// Un tour en cours.
#[derive(Debug, Clone)]
pub(crate) struct Tour {
    id: u64,
    auteur: Auteur,
    titre: String,
    /// Le message de sa réponse.
    message: Option<String>,
    /// Les fichiers que ses outils ont cités.
    cites: BTreeSet<String>,
    /// Seulement le temps de faire entrer un travail fait ailleurs : rien
    /// d'autre que ses fichiers cités n'est de lui.
    entree: bool,
}

/// À qui revient un fichier changé.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Part {
    /// À un tour qui le mesurera lui-même.
    Laisser,
    Tour(u64),
    Plusieurs,
    Dehors,
}

/// À qui revient `chemin` pendant ces tours ; `finit` : celui qui s'achève.
fn part(tours: &[Tour], chemin: &str, finit: Option<u64>) -> Part {
    let mut citent = tours.iter().filter(|t| t.cites.contains(chemin));
    match (citent.next(), citent.next()) {
        (Some(_), Some(_)) => Part::Plusieurs,
        (Some(t), None) if finit.is_some_and(|f| f != t.id) => Part::Laisser,
        (Some(t), None) => Part::Tour(t.id),
        (None, _) => {
            let entre = tours.iter().any(|t| t.entree && Some(t.id) == finit);
            let mut autres = tours.iter().filter(|t| !t.entree);
            match (autres.next(), autres.next()) {
                (None, _) => Part::Dehors,
                (Some(_), _) if entre => Part::Laisser,
                (Some(seul), None) => Part::Tour(seul.id),
                _ => Part::Plusieurs,
            }
        }
    }
}

/// La première ligne d'une demande, pour nommer ce qu'elle a changé.
pub(super) fn titre(demande: &str) -> String {
    let ligne = demande.lines().map(str::trim).find(|l| !l.is_empty());
    let ligne = ligne.unwrap_or(tr!("Changements"));
    match ligne.char_indices().nth(MAX_TITRE) {
        Some((fin, _)) => format!("{}…", ligne[..fin].trim_end()),
        None => ligne.to_string(),
    }
}

/// La date et l'heure de maintenant, en RFC 3339.
pub(super) fn maintenant() -> String {
    time::OffsetDateTime::now_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default()
}

impl Code {
    /// Range les changements, une version par auteur. Rend `true` s'il y en a.
    fn ranger(
        &self,
        h: &Historique,
        r: &Reglages,
        traces: Vec<Trace>,
        tours: &[Tour],
        finit: Option<u64>,
    ) -> Result<bool, Echec> {
        let mut parts: BTreeMap<u64, Vec<Trace>> = BTreeMap::new();
        let (mut plusieurs, mut dehors) = (Vec::new(), Vec::new());
        for t in traces {
            match part(tours, &t.chemin, finit) {
                Part::Tour(id) => parts.entry(id).or_default().push(t),
                Part::Dehors => dehors.push(t),
                Part::Plusieurs | Part::Laisser => plusieurs.push(t),
            }
        }
        let quand = maintenant();
        let travail = r.racines.travail().to_string_lossy();
        let une = |auteur: &Auteur,
                   message: Option<&str>,
                   titre: &str,
                   traces: &[Trace]|
         -> Result<bool, Echec> {
            if traces.is_empty() {
                return Ok(false);
            }
            h.ajouter(&Nouvelle {
                quand: &quand,
                auteur,
                message,
                titre,
                travail: &travail,
                simple: false,
                traces,
            })?;
            Ok(true)
        };
        let mut fait = une(
            &Auteur::dehors(),
            None,
            binome_langue::dire(DEHORS),
            &dehors,
        )?;
        for t in &dehors {
            h.noter(&Note {
                chemin: t.chemin.clone(),
                genre: t.genre(),
                dehors: true,
            })?;
        }
        for t in tours {
            let traces = parts.remove(&t.id).unwrap_or_default();
            fait |= une(&t.auteur, t.message.as_deref(), &t.titre, &traces)?;
        }
        let titre = tr!("Pendant plusieurs tours");
        fait |= une(&Auteur::plusieurs_agents(), None, titre, &plusieurs)?;
        Ok(fait)
    }

    /// Mesure tout. `tours` : ceux à qui revient ce qui a changé.
    pub(super) fn mesurer(
        &self,
        h: &Historique,
        r: &Reglages,
        tours: &[Tour],
        finit: Option<u64>,
    ) -> Result<(), Echec> {
        // Sans agent au travail, ce qui change dès le départ d'un tour
        // attend la fin de ce tour.
        let jusqua = || {
            let depart = self.depart.load(Ordering::Acquire);
            tours.is_empty().then_some(depart)
        };
        let traces = mesure::mesurer(
            h,
            &Regard {
                racines: &r.racines,
                limite: r.limite,
                jusqua: &jusqua,
                laisser: &|c| self.est_ferme() || part(tours, c, finit) == Part::Laisser,
            },
        )?;
        if traces.is_empty() {
            return Ok(());
        }
        let chemins = traces.iter().map(|t| t.chemin.clone()).collect();
        let fait = self.ranger(h, r, traces, tours, finit)?;
        h.purger(r.limite)?;
        if fait {
            self.annoncer(Some(chemins), true, false);
        }
        Ok(())
    }

    /// Un dossier jamais mesuré l'est avant qu'on y écrive : sinon la première
    /// mesure ne saurait pas ce qu'il y avait.
    pub(super) fn assurer(&self, h: &Historique, r: &Reglages) -> Result<(), Echec> {
        let connues = h.racines()?;
        let manque = r
            .racines
            .toutes()
            .iter()
            .any(|(racine, _, ecriture)| *ecriture && !connues.contains(&racine.prefixe()));
        if r.limite == 0 || !manque {
            return Ok(());
        }
        let tours = self.en_cours();
        self.mesurer(h, r, &tours, None)
    }

    /// Range un changement trouvé juste avant que Binome écrive ce fichier :
    /// il revient à l'agent au travail, sinon au dehors.
    pub(super) fn relever(
        &self,
        h: &Historique,
        r: &Reglages,
        trace: Option<Trace>,
    ) -> Result<(), Echec> {
        if let Some(trace) = trace {
            let tours = self.en_cours();
            self.ranger(h, r, vec![trace], &tours, None)?;
        }
        Ok(())
    }

    pub(super) fn en_cours(&self) -> Vec<Tour> {
        verrou(&self.tours).clone()
    }

    /// Les outils du tour `id` ont cité ces fichiers.
    fn citer(&self, id: u64, chemins: impl IntoIterator<Item = String>) {
        if let Some(t) = verrou(&self.tours).iter_mut().find(|t| t.id == id) {
            t.cites.extend(chemins);
        }
    }

    /// Un agent commence un tour : ce qui a changé jusqu'ici n'est pas de lui.
    pub(crate) fn commencer(self: &Arc<Self>, agent: &str, nom: &str, demande: &str) -> EnTour {
        self.ouvrir_tour(agent, nom, demande, false)
    }

    /// Le travail d'un agent, fait ailleurs, entre dans le projet : les
    /// fichiers à citer sont de lui, le reste non.
    pub(crate) fn faire_entrer(self: &Arc<Self>, agent: &str, nom: &str, demande: &str) -> EnTour {
        self.ouvrir_tour(agent, nom, demande, true)
    }

    fn ouvrir_tour(
        self: &Arc<Self>,
        agent: &str,
        nom: &str,
        demande: &str,
        entree: bool,
    ) -> EnTour {
        let id = self.prochain.fetch_add(1, Ordering::Relaxed);
        let seul = {
            let mut tours = verrou(&self.tours);
            tours.push(Tour {
                id,
                auteur: Auteur::agent(agent, nom),
                titre: titre(demande),
                message: None,
                cites: BTreeSet::new(),
                entree,
            });
            if tours.len() == 1 {
                self.depart.store(i64::MAX, Ordering::Release);
            }
            tours.len() == 1
        };
        // Pendant le tour d'un autre, ce qui change est peut-être de lui.
        let debut = seul.then(|| {
            let code = Arc::clone(self);
            tokio::task::spawn_blocking(move || {
                dire(
                    code.reglages()
                        .and_then(|r| code.en_lot(|h| code.mesurer(h, &r, &[], None))),
                );
            })
        });
        EnTour {
            code: Arc::clone(self),
            id,
            en_copie: false,
            debut,
            parti: false,
            fini: false,
        }
    }

    /// La mesure de la fin d'un tour.
    fn terminer(&self, id: u64) {
        let fait = self.reglages().and_then(|r| {
            self.en_lot(|h| {
                let tours = self.en_cours();
                let fait = self.mesurer(h, &r, &tours, Some(id));
                self.retirer(id);
                fait
            })
        });
        self.retirer(id);
        dire(fait);
    }

    fn retirer(&self, id: u64) {
        verrou(&self.tours).retain(|t| t.id != id);
    }
}

#[mutants::skip] // journalisation seulement : un tour ne s'arrête pas pour une mesure
pub(super) fn dire(fait: Result<(), Echec>) {
    if let Err(e) = fait {
        tracing::debug!("versions : mesure impossible : {}", e.texte());
    }
}

/// Un tour en cours. Lâché avant [`EnTour::finir`] (agent retiré, moteur
/// arrêté net), il se mesure quand même.
pub(crate) struct EnTour {
    code: Arc<Code>,
    /// 0 : un tour en copie, que [`Code`] ne suit pas.
    id: u64,
    en_copie: bool,
    debut: Option<JoinHandle<()>>,
    /// L'agent a pu commencer à écrire.
    parti: bool,
    fini: bool,
}

impl Code {
    /// Le tour d'un agent dans sa copie : rien n'est à mesurer dans le
    /// projet, seule sa copie change.
    pub(crate) fn commencer_en_copie(self: &Arc<Self>) -> EnTour {
        EnTour {
            code: Arc::clone(self),
            id: 0,
            en_copie: true,
            debut: None,
            parti: false,
            fini: false,
        }
    }
}

impl EnTour {
    /// Attend (peu) la mesure du début, puis rend ce que l'humain a changé
    /// depuis le dernier tour de cet agent.
    pub(crate) async fn debut(&mut self, agent: &str) -> Vec<Note> {
        if self.en_copie {
            return Vec::new();
        }
        let (debut, code, agent) = (self.debut.take(), Arc::clone(&self.code), agent.to_string());
        let lire = async move {
            if let Some(debut) = debut {
                let _ = debut.await;
            }
            tokio::task::spawn_blocking(move || code.nouveautes(&agent)).await
        };
        match tokio::time::timeout(ATTENTE, lire).await {
            Ok(Ok(notes)) => notes,
            _ => Vec::new(),
        }
    }

    /// Attend (peu) la mesure du début, sans rien en dire.
    #[mutants::skip] // sans cette attente, seul un disque lent changerait le résultat
    pub(crate) async fn mesurer_avant(&mut self) {
        if let Some(debut) = self.debut.take() {
            let _ = tokio::time::timeout(ATTENTE, debut).await;
        }
    }

    /// À appeler juste avant d'envoyer la demande à l'agent : ce qui change
    /// désormais peut être de lui. `message` : l'id de sa réponse.
    pub(crate) fn partir(&mut self, message: &str) {
        self.partir_pour(Some(message));
    }

    /// Comme [`EnTour::partir`], quand il n'y a peut-être pas de réponse.
    pub(crate) fn partir_pour(&mut self, message: Option<&str>) {
        if self.en_copie {
            return;
        }
        if let Some(t) = verrou(&self.code.tours)
            .iter_mut()
            .find(|t| t.id == self.id)
        {
            t.message = message.map(String::from);
        }
        let depart = mesure::nanos(SystemTime::now()).saturating_sub(PAS);
        self.code.depart.fetch_min(depart, Ordering::AcqRel);
        self.parti = true;
    }

    /// Les fichiers qu'un outil de l'agent vient de citer.
    pub(crate) fn citer(&self, chemins: impl IntoIterator<Item = String>) {
        self.code.citer(self.id, chemins);
    }

    /// Le tour est fini, quelle que soit la façon : attend (peu) sa mesure.
    pub(crate) async fn finir(mut self) {
        if let Some(fin) = self.lancer_la_fin() {
            let _ = tokio::time::timeout(ATTENTE, fin).await;
        }
    }

    fn lancer_la_fin(&mut self) -> Option<JoinHandle<()>> {
        if std::mem::replace(&mut self.fini, true) {
            return None;
        }
        if self.en_copie {
            self.code.annoncer_copies();
            return None;
        }
        let (code, id) = (Arc::clone(&self.code), self.id);
        match tokio::runtime::Handle::try_current() {
            Ok(h) if self.parti => Some(h.spawn_blocking(move || code.terminer(id))),
            // Il n'a rien pu écrire, ou le moteur s'arrête.
            _ => {
                code.retirer(id);
                None
            }
        }
    }
}

impl Drop for EnTour {
    fn drop(&mut self) {
        self.lancer_la_fin();
    }
}

#[cfg(test)]
mod tests;
