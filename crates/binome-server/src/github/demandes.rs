//! Lire et mener une demande de fusion.

use axum::http::StatusCode;
use binome_langue::tr;
use futures_util::future::join_all;
use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::client::Client;
use super::lecture::{self, Demande, Fichier, Fil, Mot, Test};
use crate::cartes::api::Refus;
use crate::depot::{Paire, paire_d_octets};

/// GitHub rend une liste cent par cent, et Binome en lit trois pages.
const PAGE: usize = 100;
const PAGES: usize = 3;

const FILS: &str = "query($p: String!, $n: String!, $d: Int!) { repository(owner: $p, name: $n) { pullRequest(number: $d) { reviewThreads(first: 100) { pageInfo { hasNextPage } nodes { id path line startLine diffSide isResolved comments(first: 50) { nodes { author { login } body createdAt } } } } } } }";
const REPONDRE: &str = "mutation($id: ID!, $texte: String!) { addPullRequestReviewThreadReply(input: { pullRequestReviewThreadId: $id, body: $texte }) { clientMutationId } }";
const REGLER: &str =
    "mutation($id: ID!) { resolveReviewThread(input: { threadId: $id }) { clientMutationId } }";
const ROUVRIR: &str =
    "mutation($id: ID!) { unresolveReviewThread(input: { threadId: $id }) { clientMutationId } }";
const PRETE: &str = "mutation($id: ID!) { markPullRequestReadyForReview(input: { pullRequestId: $id }) { clientMutationId } }";

/// Un dépôt de GitHub, vu avec l'accès relié.
pub(super) struct Depot {
    pub(super) client: Client,
    pub(super) proprietaire: String,
    pub(super) nom: String,
    /// Le compte relié.
    pub(super) moi: Option<String>,
}

/// Une demande ouverte dans la carte.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Detail {
    #[serde(flatten)]
    demande: Demande,
    corps: String,
    /// Le dernier commit de la demande : tout ce qui suit parle de lui.
    tete: String,
    /// Le commit d'où elle est partie.
    base: String,
    /// L'humain relié en est l'auteur : il ne peut pas l'approuver.
    moi: bool,
    /// Il a le droit de fusionner.
    droit: bool,
    /// Ce que GitHub dit de la fusion : `clean`, `dirty`, `blocked`…
    fusion: String,
    methodes: Vec<&'static str>,
    /// GitHub efface lui-même la branche après la fusion.
    efface_seul: bool,
    plus: u64,
    moins: u64,
    commits: u64,
    fichiers: Vec<Fichier>,
    fichiers_en_tout: u64,
    tests: Vec<Test>,
    /// Pourquoi les tests ne se lisent pas.
    tests_caches: Option<String>,
    fils: Vec<Fil>,
    conversation: Vec<Mot>,
    /// Il y a trop de remarques pour tout montrer.
    tronque: bool,
}

#[derive(Deserialize)]
pub(super) struct Neuve {
    titre: String,
    #[serde(default)]
    corps: String,
    de: String,
    vers: String,
    #[serde(default)]
    brouillon: bool,
}

/// Une remarque sur des lignes de l'après.
#[derive(Deserialize)]
pub(super) struct Remarque {
    chemin: String,
    de: u64,
    a: u64,
    texte: String,
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Verdict {
    Commenter,
    Approuver,
    Changements,
}

#[derive(Deserialize)]
pub(super) struct Relecture {
    verdict: Verdict,
    #[serde(default)]
    texte: String,
    /// Le commit que l'humain a lu.
    tete: String,
    #[serde(default)]
    remarques: Vec<Remarque>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Fusion {
    methode: Methode,
    /// Le commit que l'humain a lu : un autre arrivé depuis arrête tout.
    tete: String,
    #[serde(default)]
    effacer_branche: bool,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Methode {
    Merge,
    Squash,
    Rebase,
}

fn vide(texte: &str) -> Refus {
    Refus(StatusCode::BAD_REQUEST, texte.into())
}

impl Depot {
    /// `/repos/<propriétaire>/<nom>/<suite>`.
    fn chemin<'a>(&'a self, suite: &[&'a str]) -> Vec<&'a str> {
        let debut = ["repos", &self.proprietaire, &self.nom];
        debut.into_iter().chain(suite.iter().copied()).collect()
    }

    async fn lire(&self, suite: &[&str], q: &[(&str, &str)]) -> Result<Value, Refus> {
        self.client.lire(&self.chemin(suite), q).await
    }

    async fn faire(&self, m: Method, suite: &[&str], corps: Value) -> Result<Value, Refus> {
        self.client.faire(m, &self.chemin(suite), &corps).await
    }

    /// Une liste entière, ou ses trois premières pages ; `cle` : où elle est
    /// dans la réponse. Dit aussi si elle est coupée.
    async fn tout(&self, suite: &[&str], cle: Option<&str>) -> Result<(Value, bool), Refus> {
        let mut out = Vec::new();
        for page in 1..=PAGES {
            let n = page.to_string();
            let q = [("per_page", "100"), ("page", n.as_str())];
            let mut r = self.lire(suite, &q).await?;
            let l = match cle {
                Some(c) => r[c].take(),
                None => r,
            };
            let l = l.as_array().cloned().unwrap_or_default();
            let derniere = l.len() < PAGE;
            out.extend(l);
            if derniere {
                return Ok((out.into(), false));
            }
        }
        Ok((out.into(), true))
    }

    pub(super) async fn lister(&self, fermees: bool) -> Result<Vec<Demande>, Refus> {
        let etat = if fermees { "closed" } else { "open" };
        let q = [
            ("state", etat),
            ("sort", "updated"),
            ("direction", "desc"),
            ("per_page", "50"),
        ];
        Ok(lecture::demandes(&self.lire(&["pulls"], &q).await?))
    }

    /// Les branches qui peuvent recevoir une demande, celle du dépôt d'abord.
    pub(super) async fn bases(&self) -> Result<Vec<String>, Refus> {
        let (depot, branches) =
            tokio::try_join!(self.lire(&[], &[]), self.tout(&["branches"], None))?;
        let mut out: Vec<String> = depot["default_branch"]
            .as_str()
            .into_iter()
            .map(String::from)
            .collect();
        for b in branches.0.as_array().into_iter().flatten() {
            let nom = b["name"].as_str().unwrap_or_default().to_string();
            if !out.contains(&nom) {
                out.push(nom);
            }
        }
        Ok(out)
    }

    pub(super) async fn ouvrir(&self, d: &Neuve) -> Result<Demande, Refus> {
        let titre = d.titre.trim();
        if titre.is_empty() {
            return Err(vide(tr!("Donne un titre à la demande.")));
        }
        let corps = json!({
            "title": titre, "body": d.corps.trim(), "head": d.de, "base": d.vers, "draft": d.brouillon,
        });
        let v = self.faire(Method::POST, &["pulls"], corps).await?;
        Ok(lecture::demande(&v))
    }

    /// Ce que les vérifications disent du commit `tete`.
    async fn tests(&self, tete: &str) -> (Vec<Test>, Option<String>) {
        let verifications = ["commits", tete, "check-runs"];
        let etats = ["commits", tete, "status"];
        let (verifications, etats) = tokio::join!(
            self.tout(&verifications, Some("check_runs")),
            self.lire(&etats, &[("per_page", "100")])
        );
        let autres = etats.map(|v| lecture::etats(&v)).unwrap_or_default();
        let lus = match verifications {
            Ok((l, _)) => Ok(lecture::verifications(&json!({ "check_runs": l }))),
            // Un jeton à droits choisis n'a jamais droit aux vérifications :
            // celles de GitHub Actions se lisent autrement.
            Err(Refus(StatusCode::FORBIDDEN | StatusCode::NOT_FOUND, _)) => {
                self.travaux(tete).await
            }
            Err(e) => Err(e),
        };
        match lus {
            Ok(mut l) => {
                l.extend(autres);
                (l, None)
            }
            Err(e) => (autres, Some(e.1)),
        }
    }

    async fn travaux(&self, tete: &str) -> Result<Vec<Test>, Refus> {
        let q = [("head_sha", tete), ("per_page", "50")];
        let executions = self.lire(&["actions", "runs"], &q).await?;
        let ids = executions["workflow_runs"].as_array().into_iter().flatten();
        let ids: Vec<String> = ids.map(|r| r["id"].to_string()).collect();
        let lus = join_all(ids.iter().map(async |id| {
            let suite = ["actions", "runs", id, "jobs"];
            self.tout(&suite, Some("jobs")).await
        }))
        .await;
        let mut out = Vec::new();
        for l in lus {
            out.extend(lecture::travaux(&json!({ "jobs": l?.0 })));
        }
        Ok(out)
    }

    pub(super) async fn detail(&self, numero: u64) -> Result<Detail, Refus> {
        let n = numero.to_string();
        let v = self.lire(&["pulls", &n], &[]).await?;
        let texte = |v: &Value| v.as_str().unwrap_or_default().to_string();
        let nombre = |c: &str| v[c].as_u64().unwrap_or_default();
        let tete = texte(&v["head"]["sha"]);
        let deux = format!("{}...{tete}", texte(&v["base"]["sha"]));
        let compare = ["compare", deux.as_str()];
        // La deuxième page n'a pas les différences, que Binome ne lit pas là.
        let sans_fichiers = [("per_page", "1"), ("page", "2")];
        let fils = json!({ "p": self.proprietaire, "n": self.nom, "d": numero });
        let fichiers = ["pulls", &n, "files"];
        let commentaires = ["issues", &n, "comments"];
        let avis = ["pulls", &n, "reviews"];
        let (depot, compare, fichiers, fils, commentaires, avis, (tests, tests_caches)) = tokio::join!(
            self.lire(&[], &[]),
            self.lire(&compare, &sans_fichiers),
            self.tout(&fichiers, None),
            self.client.graphql(FILS, fils),
            self.tout(&commentaires, None),
            self.tout(&avis, None),
            self.tests(&tete),
        );
        let (depot, compare, mut fils) = (depot?, compare?, fils?);
        let (commentaires, avis) = (commentaires?, avis?);
        let fils = fils["repository"]["pullRequest"]["reviewThreads"].take();
        let demande = lecture::demande(&v);
        Ok(Detail {
            corps: texte(&v["body"]),
            base: texte(&compare["merge_base_commit"]["sha"]),
            moi: self.moi.as_deref() == Some(&demande.auteur),
            droit: depot["permissions"]["push"] == true,
            fusion: texte(&v["mergeable_state"]),
            methodes: lecture::methodes(&depot),
            efface_seul: depot["delete_branch_on_merge"] == true,
            plus: nombre("additions"),
            moins: nombre("deletions"),
            commits: nombre("commits"),
            fichiers: lecture::fichiers(&fichiers?.0),
            fichiers_en_tout: nombre("changed_files"),
            tests,
            tests_caches,
            tronque: commentaires.1 || avis.1 || fils["pageInfo"]["hasNextPage"] == true,
            fils: lecture::fils(&fils["nodes"]),
            conversation: lecture::conversation(&commentaires.0, &avis.0),
            demande,
            tete,
        })
    }

    /// Un fichier à un commit ; `None` : il n'y est pas.
    async fn contenu(&self, chemin: &str, commit: &str) -> Result<Option<Vec<u8>>, Refus> {
        let mut suite = vec!["contents"];
        suite.extend(chemin.split('/'));
        let chemin = self.chemin(&suite);
        let brut = "application/vnd.github.raw+json";
        let lu = self
            .client
            .demander(Method::GET, &chemin, &[("ref", commit)], None, brut)
            .await;
        match lu {
            Ok(r) => Ok(Some(r)),
            Err(Refus(StatusCode::NOT_FOUND, _)) => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// Le fichier avant et après la demande ; `de` : son nom d'avant.
    pub(super) async fn paire(
        &self,
        chemin: &str,
        de: Option<&str>,
        base: &str,
        tete: &str,
    ) -> Result<Paire, Refus> {
        let (avant, apres) = tokio::try_join!(
            self.contenu(de.unwrap_or(chemin), base),
            self.contenu(chemin, tete)
        )?;
        if avant.is_none() && apres.is_none() {
            return Err(Refus(
                StatusCode::NOT_FOUND,
                tr!("GitHub ne trouve pas « {chemin} »."),
            ));
        }
        Ok(paire_d_octets(avant, apres))
    }

    /// Ce qui a échoué dans un travail de GitHub Actions.
    pub(super) async fn journal(&self, travail: u64) -> Result<String, Refus> {
        let id = travail.to_string();
        let chemin = self.chemin(&["actions", "jobs", &id, "logs"]);
        let accepte = "application/vnd.github+json";
        let r = self
            .client
            .demander(Method::GET, &chemin, &[], None, accepte)
            .await?;
        Ok(lecture::utile(&r))
    }

    pub(super) async fn relire(&self, numero: u64, r: &Relecture) -> Result<(), Refus> {
        let n = numero.to_string();
        let texte = r.texte.trim();
        if r.remarques.is_empty() && r.verdict == Verdict::Commenter {
            if texte.is_empty() {
                return Err(vide(tr!("Écris un mot, ou commente des lignes.")));
            }
            let corps = json!({ "body": texte });
            let suite = ["issues", &n, "comments"];
            return self.faire(Method::POST, &suite, corps).await.map(|_| ());
        }
        if texte.is_empty() && r.verdict == Verdict::Changements {
            return Err(vide(tr!("Dis en un mot ce qui doit changer.")));
        }
        let remarque = |c: &Remarque| {
            let mut v =
                json!({ "path": c.chemin, "line": c.a, "side": "RIGHT", "body": c.texte.trim() });
            if c.de < c.a {
                v["start_line"] = c.de.into();
                v["start_side"] = "RIGHT".into();
            }
            v
        };
        let mut corps = json!({
            "commit_id": r.tete,
            "event": match r.verdict {
                Verdict::Commenter => "COMMENT",
                Verdict::Approuver => "APPROVE",
                Verdict::Changements => "REQUEST_CHANGES",
            },
            "comments": r.remarques.iter().map(remarque).collect::<Vec<_>>(),
        });
        if !texte.is_empty() {
            corps["body"] = texte.into();
        }
        let suite = ["pulls", &n, "reviews"];
        self.faire(Method::POST, &suite, corps).await.map(|_| ())
    }

    pub(super) async fn repondre(&self, fil: &str, texte: &str) -> Result<(), Refus> {
        let texte = texte.trim();
        if texte.is_empty() {
            return Err(vide(tr!("Écris une réponse.")));
        }
        let v = json!({ "id": fil, "texte": texte });
        self.client.graphql(REPONDRE, v).await.map(|_| ())
    }

    pub(super) async fn regler(&self, fil: &str, regle: bool) -> Result<(), Refus> {
        let requete = if regle { REGLER } else { ROUVRIR };
        let v = json!({ "id": fil });
        self.client.graphql(requete, v).await.map(|_| ())
    }

    pub(super) async fn sortir_du_brouillon(&self, numero: u64) -> Result<(), Refus> {
        let v = self.lire(&["pulls", &numero.to_string()], &[]).await?;
        let id = json!({ "id": v["node_id"] });
        self.client.graphql(PRETE, id).await.map(|_| ())
    }

    /// Fait entrer dans la branche de la demande ce que l'autre a de neuf.
    pub(super) async fn mettre_a_jour(&self, numero: u64, tete: &str) -> Result<(), Refus> {
        let n = numero.to_string();
        let corps = json!({ "expected_head_sha": tete });
        self.faire(Method::PUT, &["pulls", &n, "update-branch"], corps)
            .await
            .map(|_| ())
    }

    /// Ferme la demande sans la fusionner, ou la rouvre.
    pub(super) async fn fermer(&self, numero: u64, fermee: bool) -> Result<(), Refus> {
        let etat = json!({ "state": if fermee { "closed" } else { "open" } });
        let n = numero.to_string();
        self.faire(Method::PATCH, &["pulls", &n], etat)
            .await
            .map(|_| ())
    }

    /// Fusionne ce que l'humain a lu, puis efface la branche s'il le veut. Rend
    /// pourquoi elle est restée, s'il y a lieu.
    pub(super) async fn fusionner(&self, numero: u64, f: &Fusion) -> Result<Option<String>, Refus> {
        let n = numero.to_string();
        let corps = json!({ "merge_method": f.methode, "sha": f.tete });
        self.faire(Method::PUT, &["pulls", &n, "merge"], corps)
            .await?;
        if !f.effacer_branche {
            return Ok(None);
        }
        // La fusion est faite : la suite ne la fait plus échouer.
        let restee = |e: Refus| tr!("La branche reste sur GitHub. {}", e.1);
        let d = match self.lire(&["pulls", &n], &[]).await {
            Ok(v) => lecture::demande(&v),
            Err(e) => return Ok(Some(restee(e))),
        };
        if d.ailleurs {
            return Ok(None);
        }
        let mut suite = vec!["git", "refs", "heads"];
        suite.extend(d.de.split('/'));
        let efface = self.faire(Method::DELETE, &suite, Value::Null).await;
        Ok(efface.err().map(restee))
    }
}
