//! `essayer_carte` : ouvre une carte pour de vrai, dans l'interface de Binome
//! et le projet de l'agent, y fait des gestes et rend ce qu'on voit (voir
//! `docs/cartes.md`, § 5). Rien n'imite le canevas : la page est celle de
//! l'interface (`web/src/components/Essai.tsx`), le bus, l'état et les
//! fichiers sont ceux du projet.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;

use binome_core::Actor;
use binome_core::cartes::Carte;
use binome_langue::{dire, tr, trn};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::mpsc;
use tokio::time::Instant;

use super::cdp::{self, Cdp, Evenement};
use super::page;
use super::session::{REMPLIR, refus_d_ecrire};
use crate::AppState;
use crate::cartes::tunnels;
use crate::chat::Instance;
use crate::mcp::{num_arg, opt_text_arg, text_arg};
use crate::recettes::outils::Rendu;
use crate::room::Room;

/// Les cartes affichées ensemble, au plus.
const CARTES_MAX: usize = 4;
const GESTES_MAX: usize = 30;
/// L'interface et ses cartes sont là, au plus tard.
const OUVERTURE: Duration = Duration::from_secs(20);
/// Le temps qu'un geste ait un effet.
const EFFET: Duration = Duration::from_millis(120);
/// Chromium donne encore à la page les clics qui suivent de trop près
/// l'affichage d'un cadre.
const POSE: Duration = Duration::from_millis(300);
/// Attendu après le dernier geste, en secondes.
const CALME: f64 = 0.8;
const ATTENTE_MAX: f64 = 20.0;
/// Tout l'essai, avant que le pont MCP n'abandonne (120 s).
const DUREE_MAX: Duration = Duration::from_secs(90);
/// Marges de la page d'essai (`.essai` dans `canevas.css`).
const MARGE: f64 = 16.0;
/// Au plus grand, en pixels.
const COTE_MAX: f64 = 2400.0;
const TEXTE_MAX: usize = 2000;
const LIGNES_MAX: usize = 30;

const ACTIONS: [&str; 8] = [
    "cliquer",
    "double_cliquer",
    "survoler",
    "ecrire",
    "touche",
    "glisser",
    "defiler",
    "attendre",
];

/// Ce que la page d'essai montre, relu avant chaque geste.
const ETAT: &str = r#"(() => {
  const page = document.querySelector("[data-essai]");
  if (!page) return null;
  const boite = (e) => { const b = e.getBoundingClientRect(); return [b.x, b.y, b.width, b.height]; };
  return { pret: page.dataset.essai === "pret", cartes: [...page.querySelectorAll("[data-id]")].map((e) => {
    const cadre = e.querySelector("iframe");
    return { id: e.dataset.id, cadre: cadre && boite(cadre), adresse: cadre && cadre.src,
      dit: e.querySelector(".carte-figee p")?.textContent ?? null };
  }) };
})()"#;

/// Dans la carte : l'élément que désigne `cible` (un sélecteur, sinon son
/// étiquette ou son texte), ou la liste de ce qu'on peut viser.
const CHERCHER: &str = r#"(cible) => {
  try { const e = document.querySelector(cible); if (e) return e; } catch {}
  const propre = (t) => (t ?? "").replace(/\s+/g, " ").trim();
  const visible = (e) => e.getClientRects().length > 0;
  const noms = (e) => [e.getAttribute("aria-label"), e.getAttribute("title"), e.placeholder, ...[...(e.labels ?? [])].map((l) => l.textContent), e.textContent].map(propre).filter(Boolean);
  const agir = [...document.querySelectorAll("button,a,input,select,textarea,summary,[role],[tabindex],[contenteditable],[draggable=true]")].filter(visible);
  const tout = [...document.body.querySelectorAll("*")].filter(visible).reverse();
  const c = propre(cible).toLowerCase();
  for (const liste of [agir, tout]) {
    const e = liste.find((e) => noms(e).some((n) => n.toLowerCase() === c)) ?? liste.find((e) => noms(e).some((n) => n.toLowerCase().includes(c)));
    if (e) return e;
  }
  return agir.slice(0, 25).map((e) => e.tagName.toLowerCase() + " « " + (noms(e)[0] ?? "").slice(0, 60) + " »").join(", ");
}"#;

/// Amène l'élément à l'écran et rend son milieu.
const MILIEU: &str = r#"function () {
  this.scrollIntoView({ block: "nearest", inline: "nearest" });
  const b = this.getBoundingClientRect();
  return [b.x + b.width / 2, b.y + b.height / 2];
}"#;

pub(super) fn outil() -> Value {
    let taille = json!({ "type": "string", "enum": ["carte", "telephone"], "description": tr!("carte (par défaut) : à sa taille du canevas ; telephone : plein écran en 390 × 844.") });
    json!({
        "name": "essayer_carte",
        "description": tr!("Ouvre une carte pour de vrai, dans Binome et dans ce projet, y fait tes gestes et rend son image, ses erreurs, sa console, les événements échangés et son texte. C'est la façon d'essayer une carte : pas besoin de l'imiter ailleurs. Ce que les gestes changent (état, fichiers, événements) change vraiment. Pour essayer des échanges, donne les autres cartes dans « avec » : elles s'ouvrent à côté."),
        "inputSchema": {
            "type": "object",
            "properties": {
                "id": { "type": "string", "description": tr!("La carte.") },
                "avec": { "type": "array", "items": { "type": "string" }, "maxItems": CARTES_MAX - 1, "description": tr!("D'autres cartes à ouvrir en même temps.") },
                "gestes": {
                    "type": "array",
                    "maxItems": GESTES_MAX,
                    "description": tr!("Les gestes, dans l'ordre ; sans geste, la carte est seulement ouverte. cliquer, double_cliquer, survoler : une cible ou un point. ecrire : remplace le contenu d'un champ (cible, texte) ou choisit dans une liste. touche : texte vaut Enter, Escape, Control+a… glisser : depuis une cible ou un point, de dx, dy pixels. defiler : de dy pixels vers le bas. attendre : secondes."),
                    "items": {
                        "type": "object",
                        "properties": {
                            "action": { "type": "string", "enum": ACTIONS },
                            "cible": { "type": "string", "description": tr!("Un sélecteur CSS de la carte, ou le texte ou l'étiquette d'un élément.") },
                            "x": { "type": "number", "description": tr!("Sans cible : un point de la carte, en pixels depuis son coin (sous l'en-tête).") },
                            "y": { "type": "number" },
                            "dx": { "type": "number" },
                            "dy": { "type": "number" },
                            "texte": { "type": "string" },
                            "secondes": { "type": "number", "minimum": 0, "maximum": ATTENTE_MAX },
                            "carte": { "type": "string", "description": tr!("L'id d'une carte de « avec », si le geste est pour elle.") }
                        },
                        "required": ["action"]
                    }
                },
                "taille": taille,
                "theme": { "type": "string", "enum": ["encre", "papier"], "description": tr!("Sombre ou clair ; sinon celui de l'humain.") },
                "attendre": { "type": "number", "minimum": 0, "maximum": ATTENTE_MAX, "description": tr!("Les secondes entre le dernier geste et l'image (0,8 par défaut).") }
            },
            "required": ["id"]
        }
    })
}

/// Les essais en cours d'un projet : un billet par page ouverte, qui dit au nom
/// de quel agent elle agit, et les cartes qu'elle montre.
#[derive(Default)]
pub(crate) struct Essais {
    pages: Mutex<HashMap<String, (Actor, Vec<String>)>>,
    /// Un essai à la fois : un Chromium prend quelques centaines de Mo.
    tour: tokio::sync::Mutex<()>,
}

/// Un billet, repris quand l'essai finit.
struct Billet<'a>(&'a Essais, String);

impl Drop for Billet<'_> {
    fn drop(&mut self) {
        self.0.pages.lock().unwrap().remove(&self.1);
    }
}

impl Essais {
    fn ouvrir(&self, agent: Actor, cartes: Vec<String>) -> Billet<'_> {
        let billet = crate::random_token();
        let mut pages = self.pages.lock().unwrap();
        pages.insert(billet.clone(), (agent, cartes));
        Billet(self, billet)
    }

    /// L'agent au nom de qui agit la page de ce billet.
    pub(crate) fn agent(&self, billet: &str) -> Option<Actor> {
        let pages = self.pages.lock().unwrap();
        pages.get(billet).map(|(a, _)| a.clone())
    }

    /// Un agent essaie-t-il cette carte ?
    pub(crate) fn en_cours(&self, carte: &str) -> bool {
        let pages = self.pages.lock().unwrap();
        pages.values().any(|(_, c)| c.iter().any(|c| c == carte))
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Geste {
    action: String,
    cible: Option<String>,
    x: Option<f64>,
    y: Option<f64>,
    #[serde(default)]
    dx: f64,
    #[serde(default)]
    dy: f64,
    texte: Option<String>,
    secondes: Option<f64>,
    carte: Option<String>,
}

impl Geste {
    /// Ce qui manque au geste, avant d'ouvrir quoi que ce soit.
    fn verifier(&self, cartes: &[String]) -> Result<(), String> {
        let a = self.action.as_str();
        if !ACTIONS.contains(&a) {
            return Err(tr!(
                "action inconnue « {a} » (possibles : {})",
                ACTIONS.join(", ")
            ));
        }
        if let Some(c) = &self.carte
            && !cartes.contains(c)
        {
            return Err(tr!(
                "la carte « {c} » n'est pas ouverte : ajoute-la à « avec »"
            ));
        }
        let vise = self.cible.is_some() || (self.x.is_some() && self.y.is_some());
        match a {
            "cliquer" | "double_cliquer" | "survoler" | "glisser" if !vise => {
                Err(tr!("il faut une cible, ou x et y").into())
            }
            "glisser" if self.dx == 0.0 && self.dy == 0.0 => Err(tr!("il faut dx ou dy").into()),
            "defiler" if self.dy == 0.0 => Err(tr!("il faut dy").into()),
            "ecrire" if self.cible.is_none() => Err(tr!("il faut la cible, un champ").into()),
            "ecrire" | "touche" if self.texte.is_none() => Err(tr!("il faut texte").into()),
            "touche" => page::touche(self.texte.as_deref().unwrap_or_default()).map(|_| ()),
            "attendre" => attente(self.secondes.unwrap_or(1.0)).map(|_| ()),
            _ => Ok(()),
        }
    }
}

fn attente(secondes: f64) -> Result<Duration, String> {
    if (0.0..=ATTENTE_MAX).contains(&secondes) {
        return Ok(Duration::from_secs_f64(secondes));
    }
    Err(tr!("on attend de 0 à {ATTENTE_MAX} secondes"))
}

/// Ce qu'un agent demande, vérifié.
struct Demande {
    cartes: Vec<Carte>,
    gestes: Vec<Geste>,
    telephone: bool,
    theme: Option<String>,
    calme: Duration,
}

impl Demande {
    fn lire(room: &Room, args: &Value) -> Result<Self, String> {
        let mut ids = vec![text_arg(args, "id")?.to_string()];
        match args.get("avec") {
            None | Some(Value::Null) => {}
            Some(v) => {
                let autres: Vec<String> = serde_json::from_value(v.clone())
                    .map_err(|_| tr!("Argument « avec » invalide (une liste d'ids attendue)."))?;
                for a in autres {
                    if !ids.contains(&a) {
                        ids.push(a);
                    }
                }
            }
        }
        if ids.len() > CARTES_MAX {
            return Err(tr!("Au plus {CARTES_MAX} cartes à la fois."));
        }
        let cartes = ids
            .iter()
            .map(|id| {
                let c = crate::cartes::outils::carte_ou_erreur(room, id)?;
                if binome_core::cartes::Champ::TOUS
                    .iter()
                    .all(|x| c.code.champ(*x).trim().is_empty())
                {
                    return Err(tr!(
                        "La carte « {} » ({id}) n'a pas de code : rien à essayer.",
                        c.element.text.trim()
                    ));
                }
                Ok(c)
            })
            .collect::<Result<Vec<_>, String>>()?;
        let gestes: Vec<Geste> = match args.get("gestes") {
            None | Some(Value::Null) => Vec::new(),
            Some(v) => serde_json::from_value(v.clone())
                .map_err(|e| tr!("Argument « gestes » invalide : {e}."))?,
        };
        if gestes.len() > GESTES_MAX {
            return Err(tr!("Au plus {GESTES_MAX} gestes par essai."));
        }
        for (i, g) in gestes.iter().enumerate() {
            g.verifier(&ids)
                .map_err(|e| tr!("Geste {} ({}) : {e}.", i + 1, g.action))?;
        }
        let telephone = match opt_text_arg(args, "taille")? {
            None | Some("carte") => false,
            Some("telephone") => true,
            Some(_) => return Err(tr!("« taille » vaut carte ou telephone.").into()),
        };
        let theme = opt_text_arg(args, "theme")?;
        if theme.is_some_and(|t| !["encre", "papier"].contains(&t)) {
            return Err(tr!("« theme » vaut encre ou papier.").into());
        }
        Ok(Self {
            cartes,
            gestes,
            telephone,
            theme: theme.map(String::from),
            calme: attente(num_arg(args, "attendre")?.unwrap_or(CALME))
                .map_err(|e| tr!("Argument « attendre » invalide : {e}."))?,
        })
    }

    fn ids(&self) -> Vec<String> {
        self.cartes.iter().map(|c| c.element.id.clone()).collect()
    }

    /// La taille de la page : ses cartes l'une sous l'autre.
    fn ecran(&self) -> (f64, f64) {
        if self.telephone {
            return (390.0, 844.0 * self.cartes.len() as f64);
        }
        let large = self.cartes.iter().map(|c| c.element.w).fold(0.0, f64::max);
        let haut: f64 = self.cartes.iter().map(|c| c.element.h + MARGE).sum();
        (
            (large + 2.0 * MARGE).ceil().min(COTE_MAX),
            (haut + MARGE).ceil().min(COTE_MAX),
        )
    }

    /// L'adresse de la page d'essai ; le jeton est après le `#` : il ne part
    /// dans aucune requête et la carte, d'une autre origine, ne le voit pas.
    fn adresse(&self, port: u16, projet: &str, billet: &str, jeton: &str) -> String {
        let mut a = format!(
            "http://127.0.0.1:{port}/?essai={billet}&projet={projet}&cartes={}",
            self.ids().join(",")
        );
        if let Some(t) = &self.theme {
            a.push_str(&format!("&theme={t}"));
        }
        if self.telephone {
            a.push_str("&pleine=1");
        }
        a.push_str(&format!("#token={jeton}"));
        a
    }
}

/// Une carte de la page d'essai.
#[derive(Debug, Clone, Deserialize)]
struct Vue {
    id: String,
    /// Son cadre : x, y, largeur, hauteur.
    cadre: Option<[f64; 4]>,
    adresse: Option<String>,
    /// Ce que l'interface écrit à la place du cadre (figée, introuvable).
    dit: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct Page {
    pret: bool,
    cartes: Vec<Vue>,
}

/// Le navigateur d'un essai et ce qu'il a annoncé.
struct Pilote {
    cdp: Cdp,
    evenements: mpsc::UnboundedReceiver<Evenement>,
    /// La session de la page.
    page: String,
    /// Les sessions des cadres des cartes, la plus récente d'abord.
    cadres: Vec<String>,
    console: Vec<String>,
}

impl Pilote {
    /// Prend la première page du navigateur et la prépare.
    async fn preparer(
        cdp: Cdp,
        evenements: mpsc::UnboundedReceiver<Evenement>,
        demande: &Demande,
    ) -> Result<Self, String> {
        let cibles = cdp.appeler("", "Target.getTargets", json!({})).await?;
        let cible = cibles["targetInfos"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|t| t["type"] == "page")
            .ok_or(tr!("Le navigateur n'a pas de page."))?;
        let r = cdp
            .appeler(
                "",
                "Target.attachToTarget",
                json!({ "targetId": cible["targetId"], "flatten": true }),
            )
            .await?;
        let page = r["sessionId"].as_str().unwrap_or_default().to_string();
        let pilote = Self {
            cdp,
            evenements,
            page,
            cadres: Vec::new(),
            console: Vec::new(),
        };
        // Les cartes sont sur un autre site : chacune a sa session.
        pilote
            .dire(
                "Target.setAutoAttach",
                json!({ "autoAttach": true, "waitForDebuggerOnStart": false, "flatten": true }),
            )
            .await?;
        let (width, height) = demande.ecran();
        pilote
            .dire(
                "Emulation.setDeviceMetricsOverride",
                json!({ "width": width, "height": height, "deviceScaleFactor": 1, "mobile": demande.telephone }),
            )
            .await?;
        if demande.telephone {
            pilote
                .dire(
                    "Emulation.setTouchEmulationEnabled",
                    json!({ "enabled": true }),
                )
                .await?;
        }
        Ok(pilote)
    }

    /// Une commande à la page.
    async fn dire(&self, methode: &str, params: Value) -> Result<Value, String> {
        self.cdp.appeler(&self.page, methode, params).await
    }

    /// Range ce que le navigateur a annoncé depuis la dernière fois.
    fn relever(&mut self) {
        while let Ok(e) = self.evenements.try_recv() {
            let p = &e.params;
            match e.methode.as_str() {
                "Target.attachedToTarget" if p["targetInfo"]["type"] == "iframe" => {
                    let session = p["sessionId"].as_str().unwrap_or_default().to_string();
                    // Ses messages déjà écrits arrivent avec les suivants.
                    self.cdp.poster(&session, "Runtime.enable", json!({}));
                    self.cadres.insert(0, session);
                }
                "Target.detachedFromTarget" => self.cadres.retain(|s| p["sessionId"] != s.as_str()),
                "Runtime.consoleAPICalled" if self.cadres.contains(&e.session) => {
                    // Les erreurs sont celles de la carte, avec leur ligne.
                    if p["type"] != "error" && self.console.len() < LIGNES_MAX {
                        self.console.push(en_mots(&p["args"]));
                    }
                }
                _ => {}
            }
        }
    }

    async fn lire(&mut self) -> Result<Option<Page>, String> {
        let r = self
            .dire(
                "Runtime.evaluate",
                json!({ "expression": ETAT, "returnByValue": true }),
            )
            .await?;
        self.relever();
        Ok(serde_json::from_value(r["result"]["value"].clone()).unwrap_or(None))
    }

    /// Ouvre la page et attend ses cartes.
    async fn ouvrir(&mut self, adresse: &str) -> Result<Page, String> {
        let r = self
            .dire("Page.navigate", json!({ "url": adresse }))
            .await?;
        if let Some(e) = r["errorText"].as_str() {
            return Err(tr!("L'interface de Binome ne s'ouvre pas : {e}."));
        }
        let fin = Instant::now() + OUVERTURE;
        loop {
            let page = self.lire().await?;
            let vues = page.iter().flat_map(|p| &p.cartes);
            for v in vues {
                if let Some(dit) = &v.dit {
                    return Err(tr!("La carte {} ne s'ouvre pas : {dit}", v.id));
                }
            }
            match page {
                Some(p) if p.pret => {
                    tokio::time::sleep(POSE).await;
                    return Ok(p);
                }
                _ if Instant::now() >= fin => {
                    return Err(tr!(
                        "La carte ne s'est pas chargée : son code bloque-t-il la page ?"
                    )
                    .into());
                }
                _ => tokio::time::sleep(EFFET).await,
            }
        }
    }

    /// La session et le coin du cadre d'une carte.
    async fn cadre(&mut self, carte: &str) -> Result<(String, [f64; 4]), String> {
        let page = self.lire().await?;
        let vue = page.and_then(|p| p.cartes.into_iter().find(|c| c.id == carte));
        let vue = vue.ok_or(tr!("la carte n'est plus là"))?;
        if let Some(dit) = vue.dit {
            return Err(dit);
        }
        let (Some(cadre), Some(adresse)) = (vue.cadre, vue.adresse) else {
            return Err(tr!("la carte n'a pas de cadre").into());
        };
        // Un cadre s'annonce avant de connaître son adresse : elle se demande.
        for session in self.cadres.clone() {
            if self.evaluer(&session, "location.href").await? == adresse.as_str() {
                return Ok((session, cadre));
            }
        }
        Err(tr!("le cadre de la carte n'est pas joignable").into())
    }

    /// La valeur d'une expression, dans une carte.
    async fn evaluer(&self, session: &str, expression: &str) -> Result<Value, String> {
        let p = json!({ "expression": expression, "returnByValue": true });
        let mut r = self.cdp.appeler(session, "Runtime.evaluate", p).await?;
        Ok(r["result"]["value"].take())
    }

    /// L'élément d'une carte que désigne `cible`.
    async fn trouver(&self, session: &str, cible: &str) -> Result<Value, String> {
        let r = self
            .cdp
            .appeler(
                session,
                "Runtime.evaluate",
                json!({ "expression": format!("({CHERCHER})({})", json!(cible)) }),
            )
            .await?;
        let r = &r["result"];
        if r["type"] == "string" {
            let choix = r["value"].as_str().unwrap_or_default();
            return Err(if choix.is_empty() {
                tr!("rien ne répond à « {cible} », et la carte n'a rien à actionner")
            } else {
                tr!("rien ne répond à « {cible} ». Dans la carte : {choix}")
            });
        }
        Ok(r["objectId"].clone())
    }

    async fn appliquer(
        &self,
        session: &str,
        objet: &Value,
        fonction: &str,
        arguments: Value,
    ) -> Result<Value, String> {
        let r = self
            .cdp
            .appeler(
                session,
                "Runtime.callFunctionOn",
                json!({
                    "objectId": objet, "functionDeclaration": fonction, "arguments": arguments,
                    "returnByValue": true, "userGesture": true,
                }),
            )
            .await?;
        Ok(r["result"]["value"].clone())
    }

    /// Le milieu d'un élément, dans la page.
    async fn milieu(
        &self,
        session: &str,
        objet: &Value,
        cadre: [f64; 4],
    ) -> Result<(f64, f64), String> {
        let v = self.appliquer(session, objet, MILIEU, json!([])).await?;
        let coord = |i: usize| v[i].as_f64().unwrap_or_default();
        Ok((cadre[0] + coord(0), cadre[1] + coord(1)))
    }

    async fn souris(&self, sorte: &str, (x, y): (f64, f64), plus: Value) -> Result<(), String> {
        let mut p = json!({ "type": sorte, "x": x, "y": y });
        if let (Some(p), Some(plus)) = (p.as_object_mut(), plus.as_object()) {
            p.extend(plus.clone());
        }
        self.dire("Input.dispatchMouseEvent", p).await.map(|_| ())
    }

    async fn cliquer(&self, point: (f64, f64), fois: u32) -> Result<(), String> {
        self.souris("mouseMoved", point, json!({})).await?;
        for n in 1..=fois {
            let bouton = json!({ "button": "left", "clickCount": n });
            self.souris("mousePressed", point, bouton.clone()).await?;
            self.souris("mouseReleased", point, bouton).await?;
        }
        Ok(())
    }

    async fn touche(&self, nom: &str) -> Result<(), String> {
        for e in page::touche(nom)? {
            self.dire("Input.dispatchKeyEvent", e).await?;
        }
        Ok(())
    }

    async fn faire(&mut self, g: &Geste, principale: &str) -> Result<(), String> {
        if g.action == "attendre" {
            tokio::time::sleep(attente(g.secondes.unwrap_or(1.0))?).await;
            return Ok(());
        }
        let carte = g.carte.as_deref().unwrap_or(principale);
        let (session, cadre) = self.cadre(carte).await?;
        let texte = g.texte.as_deref().unwrap_or_default();
        let objet = match &g.cible {
            Some(c) => Some(self.trouver(&session, c).await?),
            None => None,
        };
        let point = match (&objet, g.x, g.y) {
            (Some(o), ..) => self.milieu(&session, o, cadre).await?,
            (None, Some(x), Some(y)) => (cadre[0] + x, cadre[1] + y),
            _ => (cadre[0] + cadre[2] / 2.0, cadre[1] + cadre[3] / 2.0),
        };
        match g.action.as_str() {
            "cliquer" => self.cliquer(point, 1).await?,
            "double_cliquer" => self.cliquer(point, 2).await?,
            "survoler" => self.souris("mouseMoved", point, json!({})).await?,
            "defiler" => {
                self.souris(
                    "mouseWheel",
                    point,
                    json!({ "deltaX": g.dx, "deltaY": g.dy }),
                )
                .await?;
            }
            "glisser" => {
                let tenu = json!({ "button": "left", "buttons": 1, "clickCount": 1 });
                self.souris("mouseMoved", point, json!({})).await?;
                self.souris("mousePressed", point, tenu.clone()).await?;
                let mut la = point;
                for i in 1..=8 {
                    let part = f64::from(i) / 8.0;
                    la = (point.0 + g.dx * part, point.1 + g.dy * part);
                    self.souris("mouseMoved", la, tenu.clone()).await?;
                }
                self.souris("mouseReleased", la, tenu).await?;
            }
            "ecrire" => {
                let objet = objet.unwrap_or_default();
                let v = self
                    .appliquer(&session, &objet, REMPLIR, json!([{ "value": texte }]))
                    .await?;
                match v.as_str().unwrap_or_default() {
                    "fait" => {}
                    "taper" => {
                        // Le clic donne le clavier au cadre de la carte.
                        self.cliquer(point, 1).await?;
                        self.touche("Control+a").await?;
                        if texte.is_empty() {
                            self.touche("Delete").await?;
                        } else {
                            self.dire("Input.insertText", json!({ "text": texte }))
                                .await?;
                        }
                    }
                    autre => {
                        return Err(refus_d_ecrire(autre, texte)
                            .unwrap_or_else(|| tr!("ce champ ne s'écrit pas").into()));
                    }
                }
            }
            _ => {
                if objet.is_some() {
                    self.cliquer(point, 1).await?;
                }
                self.touche(texte).await?;
            }
        }
        tokio::time::sleep(EFFET).await;
        Ok(())
    }

    /// Le texte affiché par une carte.
    async fn texte(&mut self, carte: &str) -> Result<String, String> {
        let (session, _) = self.cadre(carte).await?;
        let lu = self.evaluer(&session, "document.body.innerText").await?;
        let lu = lu.as_str().unwrap_or_default();
        let lignes = lu.lines().map(str::trim).filter(|l| !l.is_empty());
        Ok(couper(&lignes.collect::<Vec<_>>().join("\n")))
    }
}

/// Des arguments de console en une ligne.
fn en_mots(args: &Value) -> String {
    let mots = args.as_array().into_iter().flatten().map(|a| {
        a["value"].as_str().map_or_else(
            || {
                a.get("value")
                    .map(Value::to_string)
                    .or_else(|| a["description"].as_str().map(String::from))
                    .unwrap_or_default()
            },
            String::from,
        )
    });
    couper(&mots.collect::<Vec<_>>().join(" "))
}

fn couper(texte: &str) -> String {
    match texte.char_indices().nth(TEXTE_MAX) {
        Some((fin, _)) => format!("{}…", &texte[..fin]),
        None => texte.to_string(),
    }
}

/// Ce qui a été essayé : la carte, et combien d'`autres` avec elle.
fn titre_de_l_essai(nom: &str, id: &str, autres: usize) -> String {
    if autres == 0 {
        return tr!("Essai de la carte « {nom} » ({id}), ouverte pour de vrai dans le projet.");
    }
    trn!(
        autres,
        "Essai de la carte « {nom} » ({id}) avec {n} autre, ouverte pour de vrai dans le projet.",
        "Essai de la carte « {nom} » ({id}) avec {n} autres, ouverte pour de vrai dans le projet."
    )
}

/// Une partie du compte rendu : son titre, puis ses lignes, ou `aucune`.
fn partie(titre: &str, lignes: &[String], aucune: &str) -> String {
    match lignes {
        [] => tr!("{titre} : {aucune}."),
        _ => tr!("{titre} :\n{}", lignes.join("\n")),
    }
}

/// Ouvre, fait les gestes, attend et regarde.
async fn mener(
    pilote: &mut Pilote,
    demande: &Demande,
    adresse: &str,
) -> Result<(String, Vec<String>, Option<String>), String> {
    pilote.ouvrir(adresse).await?;
    let ids = demande.ids();
    let mut faits = Vec::new();
    for (i, g) in demande.gestes.iter().enumerate() {
        match pilote.faire(g, &ids[0]).await {
            Ok(()) => faits.push(tr!("{}. {} : fait", i + 1, g.action)),
            // La suite n'aurait plus de sens ; l'image montre où on en est.
            Err(e) => {
                let e = e.trim_end_matches('.');
                faits.push(tr!("{}. {} : raté, {e}.", i + 1, g.action));
                if i + 1 < demande.gestes.len() {
                    faits.push(tr!("Les gestes suivants n'ont pas été faits.").into());
                }
                break;
            }
        }
    }
    tokio::time::sleep(demande.calme).await;
    let texte = pilote.texte(&ids[0]).await.unwrap_or_else(|e| e);
    let image = pilote
        .dire("Page.captureScreenshot", json!({ "format": "png" }))
        .await?;
    pilote.relever();
    Ok((texte, faits, image["data"].as_str().map(String::from)))
}

/// Lance le navigateur du PC pour un essai, puis le ferme quoi qu'il arrive.
async fn dans_un_navigateur(
    programme: &Path,
    demande: &Demande,
    adresse: &str,
) -> Result<(Vec<String>, String, Vec<String>, Option<String>), String> {
    let rate = |e: std::io::Error| tr!("Le navigateur ne démarre pas : {e}.");
    let profil = tempfile::Builder::new()
        .prefix("binome-essai-")
        .tempdir()
        .map_err(rate)?;
    let mut enfant = super::commande(programme, super::options_communes(profil.path()))
        .spawn()
        .map_err(rate)?;
    let (Some(ecriture), Some(lecture)) = (enfant.stdin.take(), enfant.stdout.take()) else {
        return Err(tr!("Le navigateur ne démarre pas.").into());
    };
    let (cdp, evenements) = cdp::ouvrir(lecture, ecriture);
    let r = async {
        let mut pilote = Pilote::preparer(cdp, evenements, demande).await?;
        let (texte, faits, png) = mener(&mut pilote, demande, adresse).await?;
        Ok((pilote.console, texte, faits, png))
    };
    let r = tokio::time::timeout(DUREE_MAX, r)
        .await
        .unwrap_or_else(|_| Err(tr!("L'essai a duré trop longtemps.").into()));
    let _ = enfant.kill().await;
    r
}

pub(super) async fn essayer(
    s: &AppState,
    room: &Room,
    agent: &Instance,
    args: &Value,
) -> Result<Rendu, String> {
    let (_, acteur) = room.chat().caller(agent)?;
    let demande = Demande::lire(room, args)?;
    let programme = crate::recettes::capture::navigateur(&s.agents().search_dirs());
    let programme = programme.ok_or(dire(super::ABSENT))?;
    if s.origine().port().is_none() {
        return Err(tr!("L'origine des cartes n'est pas démarrée.").into());
    }
    let _tour = room.essais.tour.lock().await;
    if room.arrete() {
        return Err(tr!("Le projet est arrêté.").into());
    }
    let depuis = room
        .bus
        .lock()
        .unwrap()
        .lire(None, None, 1)
        .last()
        .map(|e| e.horodatage);
    let passages = room.tunnels.passages();
    let billet = room.essais.ouvrir(acteur, demande.ids());
    let adresse = demande.adresse(s.port(), &room.id, &billet.1, s.token());
    let essai = dans_un_navigateur(&programme, &demande, &adresse).await;
    drop(billet);
    let (console, texte, faits, png) = essai?;

    let premiere = &demande.cartes[0].element;
    let mut lignes = vec![titre_de_l_essai(
        premiere.text.trim(),
        &premiere.id,
        demande.cartes.len() - 1,
    )];
    if !faits.is_empty() {
        lignes.push(partie(tr!("Gestes"), &faits, ""));
    }
    let mut erreurs = Vec::new();
    for c in &demande.cartes {
        for e in room.cartes.erreurs(&c.element.id) {
            let e = e.decrire();
            let e = e.strip_prefix("- ").unwrap_or(&e);
            erreurs.push(tr!("- « {} » : {e}", c.element.text.trim()));
        }
    }
    lignes.push(partie(
        tr!("Erreurs depuis la dernière modification"),
        &erreurs,
        tr!("aucune"),
    ));
    if !console.is_empty() {
        lignes.push(partie(tr!("Console"), &console, ""));
    }
    lignes.push(tr!(
        "Événements échangés pendant l'essai :\n{}",
        crate::bus::depuis(room, depuis, LIGNES_MAX)
    ));
    let tunnels = tunnels::rapport(&demande.cartes, &passages, &room.tunnels.passages());
    if !tunnels.is_empty() {
        lignes.push(partie(tr!("Tunnels pendant l'essai"), &tunnels, ""));
    }
    lignes.push(tr!("Texte affiché :\n{texte}"));
    Ok(Rendu {
        texte: lignes.join("\n\n"),
        png,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_title_counts_the_other_cards() {
        let dit = |autres| titre_de_l_essai("A", "a1", autres);
        let fin = ", ouverte pour de vrai dans le projet.";
        assert_eq!(dit(0), format!("Essai de la carte « A » (a1){fin}"));
        assert_eq!(
            dit(1),
            format!("Essai de la carte « A » (a1) avec 1 autre{fin}")
        );
        assert_eq!(
            dit(2),
            format!("Essai de la carte « A » (a1) avec 2 autres{fin}")
        );
    }

    #[test]
    fn a_card_is_tried_until_its_page_closes() {
        let essais = Essais::default();
        let agent = Actor {
            id: "a1".into(),
            name: "Assistant".into(),
            kind: binome_core::ActorKind::Agent,
        };
        let billet = essais.ouvrir(agent, vec!["une".into(), "deux".into()]);
        assert!(essais.en_cours("une") && essais.en_cours("deux"));
        assert!(!essais.en_cours("trois"));
        drop(billet);
        assert!(!essais.en_cours("une"));
    }

    #[test]
    fn a_drag_goes_along_one_axis_or_both() {
        let g = |dx: f64, dy: f64| {
            let v = json!({ "action": "glisser", "x": 1, "y": 1, "dx": dx, "dy": dy });
            let g: Geste = serde_json::from_value(v).unwrap();
            g.verifier(&[])
        };
        for (dx, dy) in [(5.0, 0.0), (0.0, 5.0), (5.0, 5.0)] {
            assert_eq!(g(dx, dy), Ok(()));
        }
        assert_eq!(g(0.0, 0.0), Err("il faut dx ou dy".into()));
    }

    #[test]
    fn a_long_text_is_cut_between_characters() {
        assert_eq!(couper(&"é".repeat(TEXTE_MAX)), "é".repeat(TEXTE_MAX));
        assert_eq!(
            couper(&"é".repeat(TEXTE_MAX + 1)),
            format!("{}…", "é".repeat(TEXTE_MAX))
        );
    }

    #[test]
    fn a_part_without_lines_says_so() {
        assert_eq!(partie("Erreurs", &[], "aucune"), "Erreurs : aucune.");
        let deux = ["a".to_string(), "b".to_string()];
        assert_eq!(partie("Erreurs", &deux, "aucune"), "Erreurs :\na\nb");
    }

    #[test]
    fn console_arguments_are_written_on_one_line() {
        let args = json!([{ "value": "n" }, { "value": { "a": 1 } }, { "value": null }, { "description": "Map(2)" }]);
        assert_eq!(en_mots(&args), "n {\"a\":1} null Map(2)");
        assert_eq!(en_mots(&Value::Null), "");
    }

    #[test]
    fn a_wait_has_bounds() {
        assert_eq!(attente(0.0), Ok(Duration::ZERO));
        assert_eq!(attente(ATTENTE_MAX), Ok(Duration::from_secs(20)));
        assert!(attente(ATTENTE_MAX + 0.1).is_err());
        assert!(attente(f64::NAN).is_err());
    }
}
