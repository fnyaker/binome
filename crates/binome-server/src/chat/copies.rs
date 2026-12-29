//! Un agent dans sa copie de travail (voir `docs/copies.md`) : qui en a une,
//! les outils qui la mettent à jour et la rendent, et ce que sa consigne en
//! dit. Les copies elles-mêmes sont dans [`crate::code::copies`].

use std::sync::Arc;

use binome_core::protocol::ApprovalKind;
use binome_langue::{texte, tr};
use binome_store::ProjectInfo;
use binome_store::heritage::Workspace;
use binome_store::versions::Changement;
use serde_json::{Value, json};

use super::{Chat, Inner, Instance};
use crate::code::copies::{Copie, Reprise};
use crate::code::{Code, Echec};
use crate::mcp::text_arg;

/// Ce que ces outils font au projet, pas à une copie : ils n'y ont pas cours.
pub(crate) const HORS_COPIE: [&str; 6] = [
    "commiter",
    "pousser",
    "recuperer",
    "demander_avis",
    "tester_version",
    "diagnostics",
];

/// La réponse à un outil de [`HORS_COPIE`].
pub(crate) const HORS_COPIE_TEXTE: &str = texte!(
    "Tu travailles dans ta propre copie : cet outil ne voit que le projet. Rends d'abord ton travail avec rendre_copie."
);

/// Au plus autant de fichiers dans une demande à l'humain.
const MAX_LISTE: usize = 50;

pub(crate) fn tool_list() -> Vec<Value> {
    vec![
        json!({
            "name": "etat_copie",
            "description": tr!("Ce que tu as changé dans ta copie de travail, et si le projet a avancé depuis."),
            "inputSchema": { "type": "object", "properties": {} }
        }),
        json!({
            "name": "mettre_a_jour_copie",
            "description": tr!("Reprend dans ta copie ce que le projet a changé depuis. Ton travail est gardé ; un changement au même endroit laisse des marques de conflit dans le fichier, à régler toi-même."),
            "inputSchema": { "type": "object", "properties": {} }
        }),
        json!({
            "name": "rendre_copie",
            "description": tr!("Rend ton travail : les fichiers changés dans ta copie passent dans le projet, d'un bloc, une fois que l'humain a accepté. À appeler quand le travail est fini et vérifié. Si le projet a changé au même endroit, rien n'est écrit : mets d'abord ta copie à jour."),
            "inputSchema": {
                "type": "object",
                "properties": {
                    "resume": { "type": "string", "description": tr!("Ce que tu as fait, en une phrase : elle nomme la version.") },
                    "fichiers": { "type": "array", "items": { "type": "string" }, "description": tr!("Seulement ceux-là (tous par défaut).") }
                },
                "required": ["resume"]
            }
        }),
    ]
}

/// Ce que la consigne dit à un agent dans sa copie ; `tools` : il a les
/// outils de Binome.
pub(super) fn consigne(tools: bool) -> String {
    let debut = tr!(
        " Tu travailles dans ta propre copie des fichiers du projet : ce que tu y écris ne change pas le projet, et les autres ne le voient pas. Ce que .gitignore écarte (dépendances installées, .env, ce qui se construit) n'y est pas : réinstalle ce qu'il te faut. Tes commits y resteraient, n'en fais pas."
    );
    let fin = if tools {
        tr!(
            " Quand ton travail est fini et vérifié, rends-le avec rendre_copie : l'humain l'accepte, et il passe dans le projet. etat_copie dit où tu en es, mettre_a_jour_copie reprend ce que le projet a changé entre-temps."
        )
    } else {
        tr!(
            " Dis quand ton travail est fini : l'humain le reprendra dans le projet depuis la carte Code, onglet Copies."
        )
    };
    format!("{debut}{fin}")
}

/// Une ligne par fichier changé.
fn liste(fichiers: &[Changement]) -> String {
    let mut lignes: Vec<String> = fichiers
        .iter()
        .take(MAX_LISTE)
        .map(|f| {
            let genre = match f.genre.mot() {
                "cree" => tr!("créé"),
                "supprime" => tr!("supprimé"),
                _ => tr!("modifié"),
            };
            format!("- {} ({genre}, +{} −{})", f.chemin, f.plus, f.moins)
        })
        .collect();
    if fichiers.len() > MAX_LISTE {
        lignes.push(tr!("- … et {} autres", fichiers.len() - MAX_LISTE));
    }
    lignes.join("\n")
}

/// `etat_copie`.
fn etat(c: &Copie) -> String {
    if let Some(p) = &c.probleme {
        return tr!("Ta copie ne se lit pas : {p}");
    }
    let mien = if c.fichiers.is_empty() {
        tr!("Tu n'as rien changé dans ta copie.").to_string()
    } else {
        tr!("Changé dans ta copie :\n{}", liste(&c.fichiers))
    };
    let projet = match c.retard {
        0 => tr!("Elle est à jour avec le projet.").to_string(),
        n => tr!("Fichiers changés dans le projet depuis : {n} (mettre_a_jour_copie)."),
    };
    format!("{mien}\n{projet}")
}

/// Les fichiers nommés par l'agent ; `None` : tous.
fn fichiers_arg(args: &Value) -> Result<Option<Vec<String>>, String> {
    let texte = tr!("Argument « fichiers » invalide : une liste de chemins est attendue.");
    match &args["fichiers"] {
        Value::Null => Ok(None),
        Value::Array(l) => l
            .iter()
            .map(|c| c.as_str().map(|c| c.trim_start_matches("./").to_string()))
            .collect::<Option<Vec<_>>>()
            .map(Some)
            .ok_or(texte.into()),
        _ => Err(texte.into()),
    }
}

/// Fait `f` sur les copies, hors de l'exécuteur tokio.
async fn sur<T: Send + 'static>(
    code: &Arc<Code>,
    f: impl FnOnce(&Code) -> Result<T, Echec> + Send + 'static,
) -> Result<T, String> {
    let code = Arc::clone(code);
    match tokio::task::spawn_blocking(move || f(&code)).await {
        Ok(fait) => fait.map_err(|e| e.texte()),
        Err(e) => Err(tr!("Le moteur a rencontré une erreur : {e}.")),
    }
}

impl Chat {
    /// L'agent travaille-t-il dans sa copie ? Sa session en décide ; sans
    /// session, ses réglages.
    pub(crate) fn en_copie(&self, qui: &Instance) -> bool {
        let session = {
            let st = self.inner.state.lock().unwrap();
            st.agents.get(qui).and_then(|rt| rt.session.clone())
        };
        match session {
            Some(active) => active.key.place.copie.is_some(),
            None => self
                .project()
                .is_some_and(|p| self.inner.veut_une_copie(&p, qui)),
        }
    }

    /// Répond à l'outil `nom` s'il est d'ici.
    pub(crate) async fn outil_copie(
        &self,
        qui: &Instance,
        nom: &str,
        args: &Value,
    ) -> Option<Result<String, String>> {
        if !tool_list().iter().any(|t| t["name"] == nom) {
            return None;
        }
        if !self.en_copie(qui) {
            return Some(Err(tr!(
                "Tu travailles directement dans le projet : tu n'as pas de copie."
            )
            .into()));
        }
        if nom == "rendre_copie" && self.en_tournoi(qui) {
            return Some(Err(
                tr!("Dans un tournoi, c'est l'humain qui choisit : laisse ton travail dans ta copie et finis ta réponse.").into(),
            ));
        }
        let id = qui.cle();
        let code = self.code();
        Some(match nom {
            "etat_copie" => sur(code, move |c| c.copie(&id)).await.map(|c| etat(&c)),
            "mettre_a_jour_copie" => sur(code, move |c| c.mettre_a_jour_copie(&id))
                .await
                .map(|m| m.texte()),
            _ => self.rendre_copie(qui, args).await,
        })
    }

    /// L'agent court-il un tournoi ?
    fn en_tournoi(&self, qui: &Instance) -> bool {
        let prefixe = format!("{}{}", super::flux::PREFIXE, crate::tournois::PREFIXE);
        self.project().is_some_and(|p| {
            p.agents
                .iter()
                .find(|a| a.id == qui.agent())
                .and_then(|a| a.spawned_by.as_ref())
                .is_some_and(|s| s.starts_with(&prefixe))
        })
    }

    async fn rendre_copie(&self, qui: &Instance, args: &Value) -> Result<String, String> {
        let resume = text_arg(args, "resume")?.trim().to_string();
        if resume.is_empty() {
            return Err(tr!("Dis en une phrase ce que tu as fait (resume).").into());
        }
        let chemins = fichiers_arg(args)?;
        let nom = self.caller(qui)?.1.name;
        let id = qui.cle();
        let copie = sur(self.code(), move |c| c.copie(&id)).await?;
        if let Some(p) = copie.probleme {
            return Err(p);
        }
        let message = self.dernier_message(qui);
        let reprise = move |essai: bool| Reprise {
            cle: copie.id.clone(),
            chemins: chemins.clone(),
            sceau: Some(copie.sceau.clone()),
            resume: resume.clone(),
            message: message.clone(),
            essai,
        };
        // Ce qui échouerait ne se demande pas.
        let essai = reprise(true);
        let faits = sur(self.code(), move |c| c.reprendre_copie(&essai)).await?;
        let montres: Vec<Changement> = copie
            .fichiers
            .into_iter()
            .filter(|f| faits.contains(&f.chemin))
            .collect();
        let vrai = reprise(false);
        let titre = tr!("{nom} rend son travail : {}", vrai.resume);
        self.approve_detail(qui, ApprovalKind::Merge, &titre, &liste(&montres))
            .await
            .map_err(|e| {
                tr!(
                    "{e} Ton travail reste dans ta copie, et l'humain peut le reprendre quand il veut depuis la carte Code, onglet Copies."
                )
            })?;
        let faits = sur(self.code(), move |c| c.reprendre_copie(&vrai)).await?;
        Ok(tr!(
            "C'est dans le projet, en une version que l'humain peut annuler : {}.",
            crate::code::copies::noms(&faits)
        ))
    }
}

impl Inner {
    /// Ses réglages donnent-ils une copie à cet agent, dans ce fil ?
    pub(super) fn veut_une_copie(&self, project: &ProjectInfo, qui: &Instance) -> bool {
        self.agent_dans(project, qui).is_some_and(|a| {
            // Un rôle en lecture seule n'a rien à isoler : il lit le projet.
            self.effective(project, Some(&a.overrides)).workspace == Workspace::Copy
                && !self.en_lecture(project, qui)
        })
    }

    /// Efface, en arrière-plan, les copies intactes dont plus aucun agent ne
    /// se sert.
    pub(super) fn trier_copies(&self) {
        let (Ok(moteur), Ok(project)) = (
            tokio::runtime::Handle::try_current(),
            self.store.project(&self.project_id),
        ) else {
            return;
        };
        let actives: Vec<Instance> = {
            // Celui qui travaille encore dans la sienne la garde.
            let st = self.state.lock().unwrap();
            let actifs = st.agents.iter().filter(|(_, rt)| rt.running);
            actifs.map(|(qui, _)| qui.clone()).collect()
        };
        // Celles d'aujourd'hui seulement : une copie qui naît sert.
        let inutiles: Vec<String> = self
            .code
            .cles()
            .into_iter()
            .filter(|cle| {
                let qui = Instance::de_cle(cle);
                let range = self.find_channel(qui.fil()).is_some_and(|f| f.closed);
                !actives.contains(&qui) && (range || !self.veut_une_copie(&project, &qui))
            })
            .collect();
        let utile = move |cle: &str| !inutiles.iter().any(|i| i == cle);
        if let Some(salle) = self.salle.get().and_then(std::sync::Weak::upgrade) {
            salle.arreter_recettes_en_copie(|cle| !utile(cle));
        }
        let code = Arc::clone(&self.code);
        moteur.spawn_blocking(move || code.trier_copies(utile));
    }
}

#[cfg(test)]
mod tests {
    use binome_store::versions::Genre;

    use super::*;

    fn change(chemin: &str, genre: Genre) -> Changement {
        Changement {
            chemin: chemin.into(),
            genre,
            plus: 2,
            moins: 1,
            garde: true,
        }
    }

    fn copie(fichiers: Vec<Changement>, retard: usize) -> Copie {
        Copie {
            id: "a".into(),
            nom: "Ada".into(),
            quand: String::new(),
            fichiers,
            retard,
            sceau: String::new(),
            probleme: None,
        }
    }

    #[test]
    fn an_agent_reads_where_its_copy_stands() {
        assert_eq!(
            etat(&copie(vec![], 0)),
            "Tu n'as rien changé dans ta copie.\nElle est à jour avec le projet."
        );
        let trois = vec![
            change("a", Genre::Cree),
            change("b", Genre::Modifie),
            change("c", Genre::Supprime),
        ];
        assert_eq!(
            etat(&copie(trois, 4)),
            "Changé dans ta copie :\n- a (créé, +2 −1)\n- b (modifié, +2 −1)\n- c (supprimé, +2 −1)\nFichiers changés dans le projet depuis : 4 (mettre_a_jour_copie)."
        );
        let mut perdue = copie(vec![], 0);
        perdue.probleme = Some("Trop gros.".into());
        assert_eq!(etat(&perdue), "Ta copie ne se lit pas : Trop gros.");
    }

    #[test]
    fn a_long_list_is_cut() {
        let n = |n: usize| liste(&vec![change("a", Genre::Cree); n]);
        assert_eq!(n(MAX_LISTE).lines().count(), MAX_LISTE);
        assert!(!n(MAX_LISTE).contains("autres"));
        assert_eq!(n(MAX_LISTE + 2).lines().last(), Some("- … et 2 autres"));
    }

    #[test]
    fn files_are_a_list_of_paths_or_all() {
        assert_eq!(fichiers_arg(&json!({})), Ok(None));
        assert_eq!(
            fichiers_arg(&json!({ "fichiers": ["a", "./b/c"] })),
            Ok(Some(vec!["a".into(), "b/c".into()]))
        );
        assert!(fichiers_arg(&json!({ "fichiers": "a" })).is_err());
        assert!(fichiers_arg(&json!({ "fichiers": [1] })).is_err());
    }

    #[test]
    fn the_instruction_names_only_tools_the_agent_has() {
        assert!(consigne(true).contains("rends-le avec rendre_copie"));
        let sans = consigne(false);
        assert!(!sans.contains("_copie") && sans.contains("onglet Copies"));
    }
}
