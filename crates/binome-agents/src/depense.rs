//! Ce qu'une session dépense, et ce qui reste d'un abonnement, tels que le
//! harness les annonce (voir `docs/couts.md`). Rien n'est deviné ici : ce qui
//! n'est pas annoncé est absent.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Des jetons, sans jamais compter deux fois ceux du cache.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Jetons {
    /// Reçus par le modèle, hors ceux du cache, lus ou écrits.
    pub entree: u64,
    /// Écrits par le modèle, réflexion comprise.
    pub sortie: u64,
    /// Relus depuis le cache, presque gratuits.
    pub cache: u64,
    /// Reçus eux aussi, et écrits dans le cache : souvent plus chers que
    /// l'entrée.
    pub cache_ecrit: u64,
}

impl Jetons {
    /// Un `Usage` d'ACP. Selon le harness, `inputTokens` compte ou non les
    /// jetons du cache : `totalTokens` tranche.
    fn lire(v: &Value) -> Option<Self> {
        let n = |cle: &str| v[cle].as_u64();
        let (sortie, cache, ecrits) = (
            n("outputTokens").unwrap_or(0),
            n("cachedReadTokens").unwrap_or(0),
            n("cachedWriteTokens").unwrap_or(0),
        );
        // Le total compte les écritures : elles ne dépassent pas ce qui reste.
        let (entree, cache_ecrit) = match n("totalTokens") {
            Some(total) => {
                let recus = total.saturating_sub(sortie).saturating_sub(cache);
                let ecrits = ecrits.min(recus);
                (recus - ecrits, ecrits)
            }
            None => (n("inputTokens")?, ecrits),
        };
        Some(Self {
            entree,
            sortie,
            cache,
            cache_ecrit,
        })
    }

    /// Tout ce que le modèle a reçu sans le relire du cache.
    fn recus(self) -> u64 {
        self.entree.saturating_add(self.cache_ecrit)
    }

    fn plus(self, autre: Self) -> Self {
        Self {
            entree: self.entree + autre.entree,
            sortie: self.sortie + autre.sortie,
            cache: self.cache + autre.cache,
            cache_ecrit: self.cache_ecrit + autre.cache_ecrit,
        }
    }

    /// Ce qui s'est ajouté depuis `avant` ; un compteur qui recule est reparti
    /// de zéro. Les écritures de cache ne disent rien d'un recul : un harness
    /// peut les taire d'une annonce à l'autre, sans que le total bouge.
    fn depuis(self, avant: Self) -> Self {
        if self.recus() < avant.recus() || self.sortie < avant.sortie || self.cache < avant.cache {
            return self;
        }
        let recus = self.recus() - avant.recus();
        let cache_ecrit = self.cache_ecrit.saturating_sub(avant.cache_ecrit);
        let cache_ecrit = cache_ecrit.min(recus);
        Self {
            entree: recus - cache_ecrit,
            sortie: self.sortie - avant.sortie,
            cache: self.cache - avant.cache,
            cache_ecrit,
        }
    }
}

/// Ce qu'une session a dépensé depuis qu'on le lui a demandé.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Depense {
    pub jetons: Option<Jetons>,
    /// En millionièmes de dollar.
    pub cout: Option<u64>,
}

/// Un montant en dollars, en millionièmes. Une autre monnaie ne s'additionne
/// pas : elle est ignorée.
fn millioniemes(cost: &Value) -> Option<u64> {
    let montant = cost["amount"].as_f64()?;
    let dollars = cost["currency"]
        .as_str()
        .is_some_and(|c| c.eq_ignore_ascii_case("usd"));
    (dollars && montant >= 0.0).then(|| (montant * 1_000_000.0).round() as u64)
}

/// Le compte d'une session.
#[derive(Debug, Default)]
pub(crate) struct Compte {
    a_prendre: Depense,
    /// Le coût total annoncé pour la session.
    cout_total: u64,
    /// Les jetons de toute la session, pour un harness qui en tient le total.
    cumul: Option<Jetons>,
}

impl Compte {
    /// Un `usage_update` : le coût, et parfois les jetons, de toute la session.
    pub(crate) fn annonce(&mut self, update: &Value) {
        if let Some(total) = millioniemes(&update["cost"]) {
            let ajoute = total.checked_sub(self.cout_total).unwrap_or(total);
            self.cout_total = total;
            *self.a_prendre.cout.get_or_insert(0) += ajoute;
        }
        if let Some(cumul) = Jetons::lire(&update["cumulativeUsage"]) {
            let ajoute = cumul.depuis(self.cumul.unwrap_or_default());
            self.cumul = Some(cumul);
            self.ajouter(ajoute);
        }
    }

    /// La réponse à un prompt : les jetons du tour, sauf si le harness tient
    /// déjà leur total.
    pub(crate) fn fin_de_tour(&mut self, reponse: &Value) {
        if self.cumul.is_none()
            && let Some(jetons) = Jetons::lire(&reponse["usage"])
        {
            self.ajouter(jetons);
        }
    }

    fn ajouter(&mut self, jetons: Jetons) {
        let avant = self.a_prendre.jetons.unwrap_or_default();
        self.a_prendre.jetons = Some(avant.plus(jetons));
    }

    pub(crate) fn prendre(&mut self) -> Depense {
        std::mem::take(&mut self.a_prendre)
    }
}

/// Une limite de l'abonnement ou du compte, telle que le harness l'annonce.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Limite {
    /// `réserve/compteur`, le même d'une annonce à l'autre.
    pub id: String,
    /// Le nom que donne le harness, s'il en donne un.
    pub nom: Option<String>,
    /// Le nom de la réserve dont elle fait partie.
    pub reserve: Option<String>,
    /// Ce qui est utilisé, en %.
    pub utilise: Option<f64>,
    /// Quand le compteur repart (RFC 3339).
    pub renouvelle: Option<String>,
    /// La durée de la fenêtre (ISO 8601 : `PT5H`, `P7D`).
    pub fenetre: Option<String>,
    /// La limite est atteinte.
    pub epuisee: bool,
}

/// `quota/status_update` → les limites, ou rien si ce n'en est pas une.
pub(crate) fn limites(params: &Value) -> Option<Vec<Limite>> {
    let texte = |v: &Value| v.as_str().map(String::from);
    let mut liste = Vec::new();
    for reserve in params["pools"].as_array()? {
        let Some(reserve_id) = reserve["poolId"].as_str() else {
            continue;
        };
        for c in reserve["meters"].as_array().into_iter().flatten() {
            let Some(id) = c["meterId"].as_str() else {
                continue;
            };
            let part = c["used"]
                .as_f64()
                .zip(c["limit"].as_f64().filter(|l| *l > 0.0))
                .map(|(u, l)| u * 100.0 / l);
            let utilise = c["usedPercent"].as_f64().or(part);
            liste.push(Limite {
                id: format!("{reserve_id}/{id}"),
                nom: texte(&c["label"]),
                reserve: texte(&reserve["label"]),
                utilise,
                renouvelle: texte(&c["resetsAt"]),
                fenetre: texte(&c["window"]),
                epuisee: c["status"] == "exceeded" || utilise.is_some_and(|u| u >= 100.0),
            });
        }
    }
    Some(liste)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn j(entree: u64, sortie: u64, cache: u64) -> Jetons {
        Jetons {
            entree,
            sortie,
            cache,
            cache_ecrit: 0,
        }
    }

    fn ecrit(cache_ecrit: u64, jetons: Jetons) -> Jetons {
        Jetons {
            cache_ecrit,
            ..jetons
        }
    }

    #[test]
    fn cached_tokens_are_never_counted_twice() {
        // L'entrée ne compte pas le cache.
        let claude = json!({ "inputTokens": 10, "outputTokens": 20, "cachedReadTokens": 1000,
            "cachedWriteTokens": 5, "totalTokens": 1035 });
        assert_eq!(Jetons::lire(&claude), Some(ecrit(5, j(10, 20, 1000))));
        // Claude Code, Codex : elle compte le cache lu et le cache écrit.
        let tout = json!({ "inputTokens": 1015, "outputTokens": 20, "cachedReadTokens": 1000,
            "cachedWriteTokens": 5, "totalTokens": 1035 });
        assert_eq!(Jetons::lire(&tout), Jetons::lire(&claude));
        // Rien d'écrit dans le cache.
        let codex = json!({ "inputTokens": 1010, "outputTokens": 20, "cachedReadTokens": 1000,
            "totalTokens": 1030 });
        assert_eq!(Jetons::lire(&codex), Some(j(10, 20, 1000)));
        let sans_total = json!({ "inputTokens": 7, "cachedWriteTokens": 2 });
        assert_eq!(Jetons::lire(&sans_total), Some(ecrit(2, j(7, 0, 0))));
        // Le total l'emporte sur des écritures qui n'y tiennent pas.
        let trop = json!({ "outputTokens": 1, "cachedWriteTokens": 9, "totalTokens": 4 });
        assert_eq!(Jetons::lire(&trop), Some(ecrit(3, j(0, 1, 0))));
        assert_eq!(Jetons::lire(&json!({ "totalTokens": 4 })), Some(j(4, 0, 0)));
        assert_eq!(Jetons::lire(&json!({ "outputTokens": 4 })), None);
        assert_eq!(Jetons::lire(&Value::Null), None);
    }

    #[test]
    fn the_cost_of_a_session_is_taken_piece_by_piece() {
        let mut c = Compte::default();
        assert_eq!(c.prendre(), Depense::default());
        let cout = |n: f64| json!({ "cost": { "amount": n, "currency": "USD" } });
        c.annonce(&cout(0.25));
        c.annonce(&cout(0.4));
        assert_eq!(c.prendre().cout, Some(400_000));
        c.annonce(&json!({ "used": 5, "size": 10 }));
        assert_eq!(c.prendre().cout, None);
        c.annonce(&cout(0.4));
        assert_eq!(c.prendre().cout, Some(0));
        // Le compteur est reparti de zéro.
        c.annonce(&cout(0.1));
        assert_eq!(c.prendre().cout, Some(100_000));
        // Ni une autre monnaie, ni un montant impossible.
        c.annonce(&json!({ "cost": { "amount": 3.0, "currency": "EUR" } }));
        c.annonce(&cout(-1.0));
        assert_eq!(c.prendre().cout, None);
        c.annonce(&json!({ "cost": { "amount": 0.2, "currency": "usd" } }));
        assert_eq!(c.prendre().cout, Some(100_000));
    }

    #[test]
    fn tokens_come_from_the_turns_or_from_the_running_total() {
        let mut c = Compte::default();
        let u =
            |e: u64, s: u64| json!({ "inputTokens": e, "outputTokens": s, "totalTokens": e + s });
        c.fin_de_tour(&json!({ "stopReason": "end_turn", "usage": u(10, 1) }));
        c.fin_de_tour(&json!({ "usage": u(5, 2) }));
        c.fin_de_tour(&json!({ "stopReason": "end_turn" }));
        assert_eq!(c.prendre().jetons, Some(j(15, 3, 0)));
        assert_eq!(c.prendre().jetons, None);
        let cache = json!({ "usage": { "inputTokens": 1, "cachedReadTokens": 4 } });
        c.fin_de_tour(&cache);
        c.fin_de_tour(&cache);
        assert_eq!(c.prendre().jetons, Some(j(2, 0, 8)));
        // Un total tenu par le harness remplace celui des tours.
        c.annonce(&json!({ "cumulativeUsage": u(100, 10) }));
        c.annonce(&json!({ "cumulativeUsage": u(130, 11) }));
        c.fin_de_tour(&json!({ "usage": u(130, 11) }));
        assert_eq!(c.prendre().jetons, Some(j(130, 11, 0)));
        c.annonce(&json!({ "cumulativeUsage": u(131, 11) }));
        assert_eq!(c.prendre().jetons, Some(j(1, 0, 0)));
        c.annonce(&json!({ "cumulativeUsage": u(200, 4) }));
        assert_eq!(c.prendre().jetons, Some(j(200, 4, 0)));
        // Reparti de zéro, même si la réponse est aussi longue qu'avant.
        c.annonce(&json!({ "cumulativeUsage": u(3, 4) }));
        assert_eq!(c.prendre().jetons, Some(j(3, 4, 0)));
        for lus in [5, 7] {
            c.annonce(&json!({ "cumulativeUsage": {
                "inputTokens": 3, "outputTokens": 4, "cachedReadTokens": lus } }));
        }
        assert_eq!(c.prendre().jetons, Some(j(0, 0, 7)));
    }

    #[test]
    fn cache_writes_are_followed_without_moving_the_total() {
        let mut c = Compte::default();
        let u =
            |total: u64, ecrits: u64| json!({ "totalTokens": total, "cachedWriteTokens": ecrits });
        // Par tour : ils s'ajoutent.
        c.fin_de_tour(&json!({ "usage": u(10, 4) }));
        c.fin_de_tour(&json!({ "usage": u(20, 5) }));
        assert_eq!(c.prendre().jetons, Some(ecrit(9, j(21, 0, 0))));
        // Un total de session : ce qui s'est ajouté.
        let mut suivre = |total, ecrits| {
            c.annonce(&json!({ "cumulativeUsage": u(total, ecrits) }));
            c.prendre().jetons.unwrap()
        };
        assert_eq!(suivre(100, 10), ecrit(10, j(90, 0, 0)));
        assert_eq!(suivre(130, 15), ecrit(5, j(25, 0, 0)));
        // Des écritures dites plus tard : le total n'a pas reculé, rien n'est
        // recompté.
        assert_eq!(suivre(140, 60), ecrit(10, j(0, 0, 0)));
        assert_eq!(suivre(150, 0), j(10, 0, 0));
        // Il a reculé : le compteur est reparti de zéro.
        assert_eq!(suivre(149, 30), ecrit(30, j(119, 0, 0)));
    }

    #[test]
    fn limits_are_read_as_the_harness_gives_them() {
        let lues = limites(&json!({ "pools": [
            { "poolId": "plan", "label": "Plan usage", "state": "available", "meters": [
                { "meterId": "five_hour", "label": "5-hour limit", "usedPercent": 16.5,
                  "window": "PT5H", "resetsAt": "2026-12-26T05:00:00.000Z", "status": "ok" },
                { "meterId": "seven_day", "usedPercent": 100 },
                { "label": "sans id" }
            ] },
            { "meters": [{ "meterId": "x" }] },
            { "poolId": "credits", "meters": [
                { "meterId": "cap", "used": 3, "limit": 12 },
                { "meterId": "rien", "used": 3, "limit": 0, "status": "exceeded" }
            ] },
            { "poolId": "vide" }
        ] }))
        .unwrap();
        let l = |id: &str, utilise, epuisee| Limite {
            id: id.into(),
            nom: None,
            reserve: None,
            utilise,
            renouvelle: None,
            fenetre: None,
            epuisee,
        };
        assert_eq!(
            lues,
            [
                Limite {
                    nom: Some("5-hour limit".into()),
                    reserve: Some("Plan usage".into()),
                    renouvelle: Some("2026-12-26T05:00:00.000Z".into()),
                    fenetre: Some("PT5H".into()),
                    ..l("plan/five_hour", Some(16.5), false)
                },
                Limite {
                    reserve: Some("Plan usage".into()),
                    ..l("plan/seven_day", Some(100.0), true)
                },
                l("credits/cap", Some(25.0), false),
                l("credits/rien", None, true),
            ]
        );
        assert_eq!(limites(&json!({})), None);
        assert_eq!(limites(&json!({ "pools": [] })), Some(vec![]));
    }
}
