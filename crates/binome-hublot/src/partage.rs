//! Un seul bureau pour plusieurs pages et des agents (`docs/hublot.md`, § 6 et
//! 7) : qui reçoit quoi, ce que le bureau doit savoir, et qui a la main.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde_json::{Value, json};

use crate::messages::{Codec, VersBureau, VersPage};
use crate::qualite::Qualite;

/// Un agent garde la main ce temps après son dernier geste.
pub const MAIN_AGENT_MS: u64 = 60_000;
/// Une page qui n'avance plus depuis ce temps ne retient plus les autres.
const PERDUE_MS: u64 = 3_000;

// Ces refus vont à la page, qui les traduit (`REFUS`, web/src/hublot/carte.ts).
// pas-un-texte : traduit par la page
const SANS_MAIN: &str = "Prends d'abord la main.";
// pas-un-texte : traduit par la page
const RESERVE: &str = "Cette demande n'est pas pour une page.";

/// Une page affichée.
#[derive(Default)]
struct Page {
    /// Ce qu'elle sait lire ; `None` : elle ne regarde pas en direct.
    codecs: Option<Vec<Codec>>,
    /// Rien ne se décode avant une image clé.
    attend_cle: bool,
    /// Elle a trop de retard : plus d'image tant qu'elle n'en dit rien.
    perdue: bool,
    /// La dernière image dessinée.
    vue: Option<u32>,
    /// Depuis quand une autre page est plus avancée, sans qu'elle bouge.
    retard: Option<u64>,
}

impl Page {
    fn suit(&self) -> bool {
        self.codecs.is_some() && !self.perdue
    }
}

enum Main {
    Humain { page: u64, nom: String },
    Agent { agent: String, jusque: u64 },
}

/// Pourquoi un agent ne peut pas agir.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Occupe {
    Humain(String),
    Agent(String),
}

/// Ce qu'il faut envoyer.
#[derive(Debug, Default, PartialEq)]
pub struct Suite {
    pub bureau: Vec<VersBureau>,
    /// Des messages écrits pour une page.
    pub pages: Vec<(u64, Vec<u8>)>,
}

/// À qui va un message du bureau.
#[derive(Debug, PartialEq)]
pub enum Pour {
    /// Tel quel, à ces pages.
    Pages(Vec<u64>),
    /// Réécrit pour celle qui l'avait demandé.
    Une(u64, Vec<u8>),
    /// La réponse à la demande d'un agent.
    Agent(u32, VersPage),
    Personne,
}

#[derive(Default)]
pub struct Partage {
    pages: BTreeMap<u64, Page>,
    qualite: Qualite,
    /// Ce qu'on a demandé au bureau.
    regarde: Option<(Vec<Codec>, Qualite)>,
    /// Le dernier accusé transmis.
    accuse: u32,
    /// Le dernier état dit par le bureau.
    etat: Option<Vec<u8>>,
    suite: u32,
    /// Qui attend quelle réponse ; `None` : un agent.
    attentes: HashMap<u32, Option<(u64, u32)>>,
    main: Option<Main>,
    /// Les agents à prévenir quand l'humain rendra la main.
    attendent: BTreeSet<String>,
    /// Le dernier agent à s'en être servi, et quand.
    servi: Option<(String, u64)>,
}

impl Partage {
    // ---- Les pages

    /// Une page s'affiche. Rend le dernier état du bureau, à lui donner.
    pub fn arriver(&mut self, page: u64) -> Option<Vec<u8>> {
        self.pages.insert(page, Page::default());
        self.etat.clone()
    }

    /// La taille de l'écran, une fois que le bureau l'a dite.
    pub fn taille(&self) -> Option<(u16, u16)> {
        match VersPage::lire(self.etat.as_ref()?) {
            Ok(VersPage::Etat {
                largeur, hauteur, ..
            }) => Some((largeur, hauteur)),
            _ => None,
        }
    }

    pub fn partir(&mut self, page: u64) -> Suite {
        self.pages.remove(&page);
        self.attentes
            .retain(|_, qui| qui.is_none_or(|(p, _)| p != page));
        let mut suite = Suite {
            bureau: self.accorder(),
            ..Suite::default()
        };
        if self.humain().is_some_and(|(p, _)| p == page) {
            self.main = None;
            suite.bureau.push(VersBureau::Relacher);
        }
        suite
    }

    /// Une page regarde-t-elle en direct ?
    pub fn regarde(&self) -> bool {
        self.regarde.is_some()
    }

    /// Ce qu'une page envoie au bureau.
    pub fn de_la_page(&mut self, page: u64, message: VersBureau, maintenant: u64) -> Suite {
        let mut suite = Suite::default();
        let a_la_main = self.humain().is_some_and(|(p, _)| p == page);
        let refus = match &message {
            // La taille se règle dans l'état de la carte.
            VersBureau::Taille { .. } | VersBureau::Lancer { .. } | VersBureau::Relacher => {
                Some(RESERVE)
            }
            m if m.agit() && !a_la_main => Some(SANS_MAIN),
            _ => None,
        };
        if let Some(refus) = refus {
            if let Some(id) = message.id() {
                let reponse = VersPage::Reponse {
                    id,
                    erreur: Some(refus.into()),
                };
                suite.pages.push((page, reponse.en_octets()));
            }
            return suite;
        }
        let Some(p) = self.pages.get_mut(&page) else {
            return suite;
        };
        match message {
            VersBureau::Regarder { codecs, .. } => {
                *p = Page {
                    codecs: Some(codecs),
                    attend_cle: true,
                    ..Page::default()
                };
                suite.bureau = self.accorder();
                // La vidéo tourne déjà pour les autres.
                if suite.bureau.is_empty() {
                    suite.bureau.push(VersBureau::Cle);
                }
            }
            VersBureau::Arreter => {
                p.codecs = None;
                suite.bureau = self.accorder();
            }
            VersBureau::Cle => {
                p.attend_cle = true;
                p.perdue = false;
                suite.bureau.push(VersBureau::Cle);
            }
            VersBureau::Recu { numero, octets, ms } => {
                p.vue = Some(numero);
                p.retard = None;
                if p.perdue {
                    p.perdue = false;
                    p.attend_cle = true;
                    suite.bureau.push(VersBureau::Cle);
                    return suite;
                }
                if self.la_plus_lente(numero, maintenant) && numero >= self.accuse {
                    self.accuse = numero;
                    suite.bureau.push(VersBureau::Recu { numero, octets, ms });
                }
            }
            mut m => {
                if let Some(id) = m.id() {
                    m.numeroter(self.attendre(Some((page, id))));
                }
                suite.bureau.push(m);
            }
        }
        suite
    }

    /// Le bureau suit la page la plus lente ; celle qui ne dit plus rien depuis
    /// longtemps ne compte plus.
    fn la_plus_lente(&mut self, numero: u32, maintenant: u64) -> bool {
        let mut oui = true;
        for p in self.pages.values_mut().filter(|p| p.suit()) {
            if p.vue.is_none_or(|v| v >= numero) {
                continue;
            }
            let depuis = *p.retard.get_or_insert(maintenant);
            if maintenant.saturating_sub(depuis) > PERDUE_MS {
                p.perdue = true;
            } else {
                oui = false;
            }
        }
        oui
    }

    /// Cette page a trop de messages en attente : elle saute des images.
    pub fn deborde(&mut self, page: u64) {
        if let Some(p) = self.pages.get_mut(&page) {
            p.perdue = true;
        }
    }

    /// Met le bureau d'accord avec ce que les pages regardent.
    fn accorder(&mut self) -> Vec<VersBureau> {
        let mut qui = self.pages.values().filter_map(|p| p.codecs.as_ref());
        let voulu = qui.next().map(|premiers| {
            let mut codecs = premiers.clone();
            for autres in qui {
                codecs.retain(|c| autres.contains(c));
            }
            (codecs, self.qualite)
        });
        if voulu == self.regarde {
            return Vec::new();
        }
        if self.regarde.is_none() {
            // Le bureau recommence à compter.
            self.accuse = 0;
        }
        self.regarde = voulu;
        vec![match &self.regarde {
            None => VersBureau::Arreter,
            Some((codecs, qualite)) => VersBureau::Regarder {
                codecs: codecs.clone(),
                qualite: *qualite,
            },
        }]
    }

    pub fn regler(&mut self, qualite: Qualite) -> Vec<VersBureau> {
        self.qualite = qualite;
        self.accorder()
    }

    // ---- Le bureau

    /// Le bureau vient de s'ouvrir, sans rien savoir d'avant.
    pub fn ouvrir(&mut self) {
        self.regarde = None;
        self.etat = None;
        self.attentes.clear();
        for p in self.pages.values_mut() {
            *p = Page::default();
        }
        if matches!(self.main, Some(Main::Agent { .. })) {
            self.main = None;
        }
    }

    /// Un message du bureau.
    pub fn du_bureau(&mut self, octets: &[u8]) -> Pour {
        match octets {
            [1, _, drapeaux, ..] => {
                let cle = drapeaux & 1 == 1;
                let mut pour = Vec::new();
                for (id, p) in self.pages.iter_mut().filter(|(_, p)| p.suit()) {
                    if cle || !p.attend_cle {
                        p.attend_cle = false;
                        pour.push(*id);
                    }
                }
                Pour::Pages(pour)
            }
            [4 | 5, ..] => self.reponse(octets),
            [sorte, ..] => {
                if *sorte == 3 {
                    self.etat = Some(octets.to_vec());
                }
                Pour::Pages(self.pages.keys().copied().collect())
            }
            [] => Pour::Personne,
        }
    }

    fn reponse(&mut self, octets: &[u8]) -> Pour {
        let Ok(mut m) = VersPage::lire(octets) else {
            return Pour::Personne;
        };
        let (VersPage::Capture { id, .. } | VersPage::Reponse { id, .. }) = &mut m else {
            return Pour::Personne;
        };
        match self.attentes.remove(id) {
            None => Pour::Personne,
            Some(None) => Pour::Agent(*id, m),
            Some(Some((page, sien))) => {
                *id = sien;
                Pour::Une(page, m.en_octets())
            }
        }
    }

    fn attendre(&mut self, qui: Option<(u64, u32)>) -> u32 {
        self.suite = self.suite.wrapping_add(1);
        self.attentes.insert(self.suite, qui);
        self.suite
    }

    /// Le numéro d'une demande d'agent.
    pub fn demande_d_agent(&mut self) -> u32 {
        self.attendre(None)
    }

    // ---- La main

    fn humain(&self) -> Option<(u64, &str)> {
        match &self.main {
            Some(Main::Humain { page, nom }) => Some((*page, nom)),
            _ => None,
        }
    }

    /// Quelqu'un a-t-il la main depuis une page ?
    pub fn humain_a_la_main(&self) -> bool {
        self.humain().is_some()
    }

    /// Prend la main, devant un agent comme devant une autre page.
    pub fn prendre(&mut self, page: u64, nom: &str) -> Vec<VersBureau> {
        let change = self.main.is_some() && self.humain().is_none_or(|(p, _)| p != page);
        self.main = Some(Main::Humain {
            page,
            nom: nom.into(),
        });
        Vec::from_iter(change.then_some(VersBureau::Relacher))
    }

    /// Rend la main, si cette page l'a.
    pub fn rendre(&mut self, page: u64) -> Vec<VersBureau> {
        if self.humain().is_none_or(|(p, _)| p != page) {
            return Vec::new();
        }
        self.main = None;
        vec![VersBureau::Relacher]
    }

    /// Les agents qui attendaient l'humain, une fois qu'il a rendu la main.
    pub fn a_prevenir(&mut self) -> Vec<String> {
        if self.humain().is_some() {
            return Vec::new();
        }
        std::mem::take(&mut self.attendent).into_iter().collect()
    }

    /// Un agent veut agir : il prend la main, ou apprend qui l'a.
    pub fn agir(&mut self, agent: &str, maintenant: u64) -> Result<(), Occupe> {
        match &self.main {
            Some(Main::Humain { nom, .. }) => {
                self.attendent.insert(agent.into());
                return Err(Occupe::Humain(nom.clone()));
            }
            Some(Main::Agent {
                agent: autre,
                jusque,
            }) if autre != agent && maintenant < *jusque => {
                return Err(Occupe::Agent(autre.clone()));
            }
            _ => {}
        }
        self.main = Some(Main::Agent {
            agent: agent.into(),
            jusque: maintenant + MAIN_AGENT_MS,
        });
        self.servir(agent, maintenant);
        Ok(())
    }

    /// Un agent s'en sert, ne serait-ce que pour regarder.
    pub fn servir(&mut self, agent: &str, maintenant: u64) {
        self.servi = Some((agent.into(), maintenant));
    }

    /// Ce que dit le moteur à une page (`docs/hublot.md`, § 6).
    pub fn etat(&self, page: u64, ouvert: bool, maintenant: u64) -> Value {
        let main = match &self.main {
            Some(Main::Humain { page: p, nom }) => {
                json!({ "sorte": "humain", "nom": nom, "moi": *p == page })
            }
            Some(Main::Agent { agent, jusque }) if maintenant < *jusque => {
                json!({ "sorte": "agent", "id": agent })
            }
            _ => Value::Null,
        };
        let recent = |quand: u64| maintenant.saturating_sub(quand) < MAIN_AGENT_MS;
        let agent = self.servi.as_ref().filter(|(_, quand)| recent(*quand));
        json!({
            "type": "etat",
            "ouvert": ouvert,
            "main": main,
            "attend": self.humain().is_some() && !self.attendent.is_empty(),
            "agent": agent.map(|(a, _)| a),
        })
    }
}
