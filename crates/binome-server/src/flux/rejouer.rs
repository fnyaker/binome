//! Rejouer une exécution (voir `docs/flux.md`, § 6) : la même entrée, en
//! gardant s'il le faut ce que les étapes d'avant ont donné. Une étape qui agit
//! (un agent, un script, le canevas) ne se refait que si l'humain le demande.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use binome_flux::doc::Fiche;
use binome_flux::gabarit;
use binome_flux::marche::{self, Marche};
use binome_flux::modele::{ERREUR, SORTIE};
use binome_flux::{Flux, Noeud, Sorte};
use binome_langue::tr;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::execution::{Etape, EtatEtape, Issue, Passage, Recit};
use super::{Lancement, Origine, Quoi};
use crate::AppState;
use crate::cartes::api::Refus;
use crate::room::Room;

/// De quelle exécution elle repart, et de quelle étape.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Rejoue {
    pub(crate) execution: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) depuis: Option<String>,
}

/// Tout ce qu'il faut pour rejouer.
#[derive(Debug, Clone)]
pub(crate) struct Rejeu {
    pub(super) de: Rejoue,
    /// Refaire aussi les étapes qui agissent.
    effets: bool,
    /// Ce que l'exécution d'origine a gardé de chaque étape.
    etapes: BTreeMap<String, Etape>,
    /// Les étapes qui ne se refont pas, et la sortie qu'elles ont prise.
    gardees: BTreeMap<String, String>,
}

/// Ce qu'il faut faire d'une étape qui doit partir.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Geste {
    Executer,
    /// Elle rend ce qu'elle avait donné.
    Rendre(Issue),
    /// Elle agirait de nouveau : à l'humain de dire.
    Demander,
}

fn slug(texte: &str) -> String {
    binome_core::modeles::identifiant(texte)
}

/// La sortie par laquelle une étape a fini, si elle a fini.
fn issue(e: &Etape, flux: &Flux, id: &str) -> Option<String> {
    match e.etat {
        EtatEtape::Finie => e.passages.last()?.branche.clone(),
        EtatEtape::Echouee => {
            let prevu = flux.partants(id).any(|l| l.sortie == ERREUR);
            prevu.then(|| ERREUR.to_string())
        }
        _ => None,
    }
}

/// `r`, qui va s'exécuter, se sert-elle de ce qu'a donné `garde` ?
fn se_sert(flux: &Flux, r: &Noeud, garde: &Noeud) -> bool {
    let relie = flux.partants(&garde.id).any(|l| l.vers == r.id);
    // Un script sans entrée reçoit tout.
    let tout = r.sorte == Sorte::Script && !r.params.contains_key("entree");
    let cite = r.params.values().any(|v| {
        let citations = gabarit::citations(v).unwrap_or_default();
        citations
            .iter()
            .any(|c| c.first().is_some_and(|n| slug(n) == garde.slug()))
    });
    relie || tout || cite
}

impl Rejeu {
    /// Rejoue `r` avec le flux tel qu'il est maintenant.
    pub(super) fn nouveau(
        r: &Recit,
        flux: &Flux,
        depuis: Option<&str>,
        effets: bool,
    ) -> Result<Rejeu, String> {
        if r.entree_infidele {
            return Err(tr!("L'entrée gardée était trop longue, ou contenait un secret : lance le flux avec ses valeurs.").into());
        }
        let source = Flux::lire(&r.definition).unwrap_or_default();
        // Une étape changée de sorte n'est plus la même.
        let meme = |id: &str| {
            let sorte = |f: &Flux| f.noeud(id).map(|n| n.sorte);
            sorte(flux).is_some() && sorte(flux) == sorte(&source)
        };
        let etapes: BTreeMap<String, Etape> = r
            .etapes
            .iter()
            .filter(|(id, _)| meme(id))
            .map(|(id, e)| (id.clone(), e.clone()))
            .collect();
        let gardees = match depuis {
            None => BTreeMap::new(),
            Some(id) => {
                let finies = etapes
                    .iter()
                    .filter_map(|(id, e)| Some((id.clone(), issue(e, flux, id)?)))
                    .collect();
                let gardees = marche::gardees(flux, &finies, id)?;
                if !r.etapes.contains_key(id) {
                    return Err(tr!("Cette étape n'avait pas été atteinte : repars d'une étape d'avant, ou du début.").into());
                }
                gardees
            }
        };
        let rejeu = Rejeu {
            de: Rejoue {
                execution: r.id.clone(),
                depuis: depuis.map(String::from),
            },
            effets,
            etapes,
            gardees,
        };
        match rejeu.inutilisable(flux) {
            Some(nom) => Err(tr!(
                "Ce qu'a donné « {nom} » était trop long pour être gardé en entier, ou contenait un secret : repars de cette étape."
            )),
            None => Ok(rejeu),
        }
    }

    /// Une étape gardée dont la valeur ne vaut plus, et qui servirait.
    fn inutilisable(&self, flux: &Flux) -> Option<String> {
        let refaites: Vec<&Noeud> = flux
            .noeuds
            .iter()
            .filter(|n| n.sorte != Sorte::Depart && !self.gardees.contains_key(&n.id))
            .collect();
        self.gardees
            .keys()
            .filter(|id| self.dernier(id).is_some_and(|p| p.infidele))
            .filter_map(|id| flux.noeud(id))
            .find(|g| refaites.iter().any(|r| se_sert(flux, r, g)))
            .map(|g| g.nom.clone())
    }

    fn dernier(&self, id: &str) -> Option<&Passage> {
        self.etapes.get(id)?.passages.last()
    }

    /// Le passage numéro `fois` (le premier est 1) ; les plus vieux d'une étape
    /// souvent répétée ne sont plus là.
    fn passage(&self, id: &str, fois: u32) -> Option<&Passage> {
        let e = self.etapes.get(id)?;
        let oublies = (e.fois as usize).checked_sub(e.passages.len())?;
        e.passages.get((fois as usize).checked_sub(oublies + 1)?)
    }

    /// La marche, les étapes gardées déjà faites.
    pub(super) fn marche(&self, flux: Flux) -> Marche {
        Marche::reprise(flux, &self.gardees)
    }

    /// Les étapes gardées, telles que le récit les montre.
    pub(super) fn etapes_gardees(&self) -> BTreeMap<String, Etape> {
        let gardee = |id: &String| {
            let mut e = self.etapes.get(id)?.clone();
            e.passages.iter_mut().for_each(|p| p.repris = true);
            Some((id.clone(), e))
        };
        self.gardees.keys().filter_map(gardee).collect()
    }

    /// Ce que les étapes gardées apportent aux gabarits.
    pub(super) fn contexte(&self, flux: &Flux) -> Map<String, Value> {
        let apport = |(id, branche): (&String, &String)| {
            let p = self.dernier(id)?;
            let v = if branche == ERREUR {
                json!({ ERREUR: p.erreur })
            } else {
                json!({ SORTIE: p.sortie })
            };
            Some((flux.noeud(id)?.slug(), v))
        };
        self.gardees.iter().filter_map(apport).collect()
    }
}

/// Où en est un rejeu.
#[derive(Default)]
pub(super) struct Avancee {
    fois: HashMap<String, u32>,
    /// Une étape a donné autre chose que la première fois.
    diverge: bool,
}

impl Avancee {
    /// L'étape `n` doit partir avec `entree`, telle qu'on la garde.
    pub(super) fn geste(&mut self, r: Option<&Rejeu>, n: &Noeud, entree: &Value) -> Geste {
        let fois = self.fois.entry(n.id.clone()).or_default();
        *fois = fois.saturating_add(1);
        let Some(r) = r else {
            return Geste::Executer;
        };
        let voulue = r.effets || r.de.depuis.as_ref() == Some(&n.id);
        let jouee = r.etapes.get(&n.id).is_some_and(|e| *fois <= e.fois);
        if voulue || !n.sorte.a_un_effet() || !jouee {
            return Geste::Executer;
        }
        let tout = n.sorte == Sorte::Script && !n.params.contains_key("entree");
        let rendu = r.passage(&n.id, *fois).filter(|p| {
            let pareille = p.entree == *entree && !(tout && self.diverge);
            pareille && !p.infidele && p.erreur.is_none()
        });
        match rendu.and_then(|p| Some((p.branche.clone()?, p.sortie.clone()))) {
            Some(issue) => Geste::Rendre(Ok(issue)),
            None => Geste::Demander,
        }
    }

    /// Une étape vient de finir ; `sortie` telle qu'on la garde.
    pub(super) fn finie(&mut self, r: Option<&Rejeu>, id: &str, sortie: &Value) {
        let Some(r) = r else { return };
        let fois = self.fois.get(id).copied().unwrap_or(1);
        self.diverge |= r.passage(id, fois).is_none_or(|p| p.sortie != *sortie);
    }
}

#[derive(Deserialize)]
pub(crate) struct Voulu {
    /// L'étape d'où repartir ; absente : du début.
    #[serde(default)]
    depuis: Option<String>,
    #[serde(default)]
    effets: bool,
    #[serde(default)]
    pas: bool,
}

impl Room {
    fn rejouer(&self, execution: &str, v: Voulu) -> Result<String, String> {
        let r = self.recit_flux(execution)?;
        if !r.etat.finie() {
            return Err(tr!("Cette exécution tourne encore.").into());
        }
        let f: Fiche = self.fiche_flux(&r.flux)?;
        let rejeu = Rejeu::nouveau(&r, &f.flux, v.depuis.as_deref(), v.effets)?;
        let l = Lancement {
            rejeu: Some(rejeu),
            pas: v.pas,
            ..Lancement::de(Origine::de("main", ""))
        };
        Ok(self
            .lancer_flux(Quoi::Fiche(Box::new(f)), r.entree, l)?
            .id
            .clone())
    }
}

fn refus(texte: String) -> Refus {
    Refus(StatusCode::CONFLICT, texte)
}

/// `POST …/flux/executions/{execution}/relancer` `{ depuis?, effets?, pas? }` :
/// la même entrée, avec le flux tel qu'il est maintenant.
pub(crate) async fn relancer(
    State(s): State<AppState>,
    Path((projet, id)): Path<(String, String)>,
    Json(v): Json<Voulu>,
) -> Result<Json<Value>, Refus> {
    let room = s.room_prete(&projet).await?;
    let execution = room.rejouer(&id, v).map_err(refus)?;
    Ok(Json(json!({ "execution": execution })))
}

#[derive(Deserialize)]
pub(crate) struct Pas {
    /// La seule étape à faire partir ; absente : toutes celles qui attendent.
    #[serde(default)]
    etape: Option<String>,
    /// Ne plus s'arrêter à chaque étape.
    #[serde(default)]
    tout: bool,
}

/// `POST …/flux/executions/{execution}/avancer` `{ etape?, tout? }` : une
/// exécution pas à pas continue.
pub(crate) async fn avancer(
    State(s): State<AppState>,
    Path((projet, id)): Path<(String, String)>,
    Json(p): Json<Pas>,
) -> Result<StatusCode, Refus> {
    let room = s.room_prete(&projet).await?;
    let e = room.execution_flux(&id);
    let parti: BTreeSet<String> =
        e.map_or_else(BTreeSet::new, |e| e.avancer(p.etape.as_deref(), p.tout));
    if parti.is_empty() {
        return Err(refus(tr!("Aucune étape n'attend.").into()));
    }
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn passage(entree: Value, sortie: Value) -> Value {
        json!({ "debut": "d", "duree": 1, "entree": entree, "sortie": sortie, "branche": "sortie" })
    }

    fn flux() -> Flux {
        Flux::lire(&json!({
            "nom": "F",
            "noeuds": [
                { "id": "d", "nom": "Départ", "sorte": "depart" },
                { "id": "a", "nom": "Avis", "sorte": "agent", "params": { "consigne": "lis" } },
                { "id": "c", "nom": "Compte", "sorte": "script", "params": { "code": "x", "entree": "{{ avis.sortie }}" } },
                { "id": "r", "nom": "Fin", "sorte": "resultat", "params": { "valeur": "{{ compte.sortie }}" } },
            ],
            "liens": [{ "de": "d", "vers": "a" }, { "de": "a", "vers": "c" }, { "de": "c", "vers": "r" }],
        }))
        .unwrap()
    }

    fn recit(etapes: Value) -> Recit {
        serde_json::from_value(json!({
            "id": "e", "flux": "f", "nom": "F", "etat": "reussie", "debut": "d",
            "origine": { "genre": "main" }, "entree": {}, "definition": flux().interne(),
            "etapes": etapes,
        }))
        .unwrap()
    }

    fn finie(passages: Vec<Value>, fois: u32) -> Value {
        json!({ "etat": "finie", "fois": fois, "passages": passages })
    }

    #[test]
    fn a_step_uses_what_it_is_linked_to_cites_or_receives_whole() {
        let mut f = flux();
        let sert = |f: &Flux, r: &str, garde: &str| {
            se_sert(f, f.noeud(r).unwrap(), f.noeud(garde).unwrap())
        };
        assert!(sert(&f, "a", "d"), "reliée, sans la citer");
        assert!(!sert(&f, "r", "a"), "ni reliée, ni citée");
        assert!(!sert(&f, "c", "d"), "un script qui choisit son entrée");
        f.liens.clear();
        assert!(sert(&f, "c", "a"), "citée seulement");
        assert!(!sert(&f, "a", "d"));
        let c = f.noeuds.iter_mut().find(|n| n.id == "c").unwrap();
        c.params.remove("entree");
        assert!(sert(&f, "c", "d"), "un script sans entrée reçoit tout");
    }

    #[test]
    fn a_step_that_acts_gives_back_what_it_gave_or_asks() {
        let entree = json!({ "consigne": "lis" });
        let mut infidele = passage(entree.clone(), json!("coupé"));
        infidele["infidele"] = json!(true);
        let mut rate = passage(entree.clone(), Value::Null);
        rate["erreur"] = json!("non");
        let etapes =
            json!({ "a": finie(vec![passage(entree.clone(), json!("oui")), infidele, rate], 4) });
        let r = Rejeu::nouveau(&recit(etapes.clone()), &flux(), None, false).unwrap();
        let n = flux().noeud("a").unwrap().clone();
        let mut a = Avancee::default();
        let mut suivant = |entree: &Value| a.geste(Some(&r), &n, entree);
        assert_eq!(suivant(&entree), Geste::Demander, "le premier est oublié");
        assert_eq!(
            suivant(&entree),
            Geste::Rendre(Ok(("sortie".into(), json!("oui"))))
        );
        assert_eq!(suivant(&entree), Geste::Demander, "coupé ou secret");
        assert_eq!(suivant(&entree), Geste::Demander, "il avait échoué");
        assert_eq!(suivant(&entree), Geste::Executer, "un tour de plus");
        // Une autre entrée, une étape sans effet, ou tout refaire.
        let mut a = Avancee::default();
        a.fois.insert("a".into(), 1);
        assert_eq!(a.geste(Some(&r), &n, &json!({})), Geste::Demander);
        let modele = Noeud {
            sorte: Sorte::Modele,
            ..n.clone()
        };
        a.fois.insert("a".into(), 1);
        assert_eq!(a.geste(Some(&r), &modele, &entree), Geste::Executer);
        let r = Rejeu::nouveau(&recit(etapes), &flux(), None, true).unwrap();
        a.fois.insert("a".into(), 1);
        assert_eq!(a.geste(Some(&r), &n, &entree), Geste::Executer);
        assert_eq!(a.geste(None, &n, &entree), Geste::Executer);
    }

    #[test]
    fn a_script_that_reads_everything_runs_again_only_after_the_same_things() {
        let mut n = flux().noeud("c").unwrap().clone();
        let etapes = json!({
            "a": finie(vec![passage(json!({}), json!("oui"))], 1),
            "c": finie(vec![passage(json!({ "code": "x" }), json!(3))], 1),
        });
        let r = Rejeu::nouveau(&recit(etapes), &flux(), None, false).unwrap();
        let entree = json!({ "code": "x" });
        let rendu = Geste::Rendre(Ok(("sortie".into(), json!(3))));
        let essai = |n: &Noeud, avis: &str| {
            let mut a = Avancee::default();
            a.finie(Some(&r), "a", &json!(avis));
            a.geste(Some(&r), n, &entree)
        };
        // Son entrée est dite : elle suffit à le reconnaître.
        assert_eq!(essai(&n, "non"), rendu);
        n.params.remove("entree");
        assert_eq!(essai(&n, "oui"), rendu);
        assert_eq!(essai(&n, "non"), Geste::Demander);
    }

    #[test]
    fn a_failure_that_the_flow_expects_is_kept_like_a_result() {
        let mut rate = passage(json!({}), Value::Null);
        rate["erreur"] = json!("non");
        let r = recit(json!({
            "a": { "etat": "echouee", "fois": 1, "passages": [rate] },
            "c": finie(vec![passage(json!({}), json!(3))], 1),
        }));
        let contexte = |f: &Flux| {
            let r = Rejeu::nouveau(&r, f, Some("c"), false).unwrap();
            Value::Object(r.contexte(f))
        };
        let mut prevu = flux();
        let lien = prevu.liens.iter_mut().find(|l| l.de == "a").unwrap();
        lien.sortie = ERREUR.into();
        assert_eq!(contexte(&prevu), json!({ "avis": { "erreur": "non" } }));
        // Sans branche « erreur », rien n'en est gardé.
        assert_eq!(contexte(&flux()), json!({}));
    }

    #[test]
    fn a_step_that_became_another_kind_starts_afresh() {
        let entree = json!({ "consigne": "lis" });
        let r = recit(json!({ "a": finie(vec![passage(entree.clone(), json!("oui"))], 1) }));
        let mut change = flux();
        let a = change.noeuds.iter_mut().find(|n| n.id == "a").unwrap();
        a.sorte = Sorte::Script;
        for (f, attendu) in [
            (flux(), Geste::Rendre(Ok(("sortie".into(), json!("oui"))))),
            (change, Geste::Executer),
        ] {
            let rejeu = Rejeu::nouveau(&r, &f, None, false).unwrap();
            let n = f.noeud("a").unwrap();
            let geste = Avancee::default().geste(Some(&rejeu), n, &entree);
            assert_eq!(geste, attendu);
        }
    }

    #[test]
    fn what_was_cut_is_never_used_again() {
        let mut coupee = passage(json!({}), json!("…"));
        coupee["infidele"] = json!(true);
        let entier = passage(json!({}), json!(3));
        let etapes = json!({ "a": finie(vec![coupee], 1), "c": finie(vec![entier], 1), "r": finie(vec![passage(json!({}), json!(3))], 1) });
        let r = recit(etapes);
        let depuis = |id: &str| Rejeu::nouveau(&r, &flux(), Some(id), false);
        assert!(depuis("c").unwrap_err().contains("« Avis »"));
        // Plus rien ne s'en sert : seul « Compte » compte.
        let bon = depuis("r").unwrap();
        assert_eq!(bon.contexte(&flux()).len(), 2);
        assert_eq!(bon.contexte(&flux())["compte"], json!({ "sortie": 3 }));
        assert!(bon.etapes_gardees()["c"].passages[0].repris);
        assert!(!bon.etapes_gardees().contains_key("r"));
        assert!(depuis("a").is_ok());
        let mut sans = r.clone();
        sans.etapes.remove("r");
        let e = Rejeu::nouveau(&sans, &flux(), Some("r"), false).unwrap_err();
        assert!(e.contains("pas été atteinte"), "{e}");
        let mut sans = r.clone();
        sans.entree_infidele = true;
        let e = Rejeu::nouveau(&sans, &flux(), None, true).unwrap_err();
        assert!(e.contains("L'entrée gardée"), "{e}");
    }
}
