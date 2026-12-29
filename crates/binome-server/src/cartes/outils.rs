//! Les outils MCP des cartes : `creer_carte`, `modifier_carte`, `lire_carte`,
//! `erreurs_carte`, `historique_carte` et `revenir_carte`. Voir
//! `docs/cartes.md` (§ 9).

use binome_core::Actor;
use binome_core::bus;
use binome_core::cartes::{self, CardNetwork, Carte, Code, Manifest, Reseau};
use binome_core::loro::LoroDoc;
use binome_core::ops;
use binome_langue::tr;
use serde_json::{Value, json};

use crate::chat::canvas::{avertir_recouvrement, check_size, place, resolve_canvas, whole};
use crate::mcp::{num_arg, opt_text_arg, text_arg};
use crate::room::Room;
use crate::rust::Phase;

/// Les outils des cartes, avec le schéma de leurs arguments.
pub(crate) fn tool_list() -> Vec<Value> {
    let id =
        json!({ "type": "string", "description": tr!("L'id de la carte (voir lire_canevas).") });
    let manifeste = json!({
        "type": "object",
        "description": tr!("Ce que la carte a le droit de faire hors d'elle-même : lit (ids d'éléments qu'elle lit), modifie (ids qu'elle modifie, avec l'accord de l'humain), reseau (origines https://hôte qu'elle joint, avec l'accord de l'humain), bibliotheques (chart.js, d3), crates (celles que prend son module Rust, parmi celles que l'humain a cochées), publie et ecoute (sujets du bus et leur type : {{ \"projet/curseur\": \"valeur\" }}, voir guide_echanges), tunnels (canaux d'octets et leur mode, complet ou direct : {{ \"projet/son\": \"direct\" }}, voir guide_echanges), fichiers (motifs des fichiers qu'elle lit, relatifs au dossier de travail ou /dossiers/<nom>/… : meca/**/*.step, notes/*.{{md,txt}}), fichiersEcrits (motifs de ceux qu'elle écrit, avec l'accord de l'humain), textes (ses textes dans d'autres langues, voir docs/sdk-cartes.md : {{ \"en\": {{ \"Ajouter\": \"Add\" }} }}), backend (son programme dans un conteneur : {{ \"langage\": \"python\" ou \"javascript\" }}, ou image et commande ; vie : vue (par défaut), ouverte, toujours ; reseau : true et projet : lire ou ecrire, avec l'accord de l'humain)."),
        "properties": {
            "lit": { "type": "array", "items": { "type": "string" } },
            "modifie": { "type": "array", "items": { "type": "string" } },
            "reseau": { "type": "array", "items": { "type": "string" } },
            "bibliotheques": { "type": "array", "items": { "type": "string", "enum": binome_core::cartes::BIBLIOTHEQUES.map(|(n, _)| n) } },
            "crates": { "type": "array", "items": { "type": "string" } },
            "tunnels": { "type": "object", "additionalProperties": { "type": "string", "enum": ["complet", "direct"] } },
            "fichiers": { "type": "array", "items": { "type": "string" } },
            "fichiersEcrits": { "type": "array", "items": { "type": "string" } },
            "backend": { "type": "object" },
            "textes": { "type": "object" }
        }
    });
    let etat = json!({ "type": "object", "description": tr!("Des clés de l'état partagé de la carte à écrire (null efface une clé) ; la carte les voit aussitôt par binome.etat.") });
    vec![
        json!({
            "name": "creer_carte",
            "description": tr!("Crée une carte interactive sur un canevas : une copie d'un modèle (modele, parametres ; voir lister_modeles), ou ton HTML/CSS/JS (titre et html, 360×240 par défaut). Elle tourne isolée : ni réseau, ni accès à Binome, sauf par l'objet binome (état partagé, thème, taille…). Prends les couleurs du thème : var(--text), var(--accent-surface)… de /binome.css, ou binome.theme.couleur(nom). Sans x ni y, elle prend la première place libre."),
            "inputSchema": {
                "type": "object",
                "properties": {
                    "modele": { "type": "string", "description": tr!("L'id d'un modèle à copier ; sans html, css, js, rust, backend ni manifeste.") },
                    "parametres": { "type": "object", "description": tr!("Les paramètres du modèle à régler (voir lire_modele) ; les autres gardent leur défaut.") },
                    "titre": { "type": "string", "description": tr!("Le titre de la carte.") },
                    "html": { "type": "string", "description": tr!("Le corps HTML (sans <html> ni <head>).") },
                    "css": { "type": "string", "description": tr!("La feuille de style de la carte.") },
                    "js": { "type": "string", "description": tr!("Le script de la carte, lancé après le HTML.") },
                    "rust": { "type": "string", "description": tr!("Facultatif, pour un calcul lourd : un module Rust (lib.rs) que Binome compile en WASM. use binome::Json; fn calculer(e: Json) -> Vec<f64> {{ … }} binome::exporter!(calculer); puis, dans js : const m = await binome.rust(); m.calculer({{ … }}). Les erreurs de compilation arrivent par erreurs_carte (docs/rust.md).") },
                    "backend": { "type": "string", "description": tr!("Facultatif : le programme de la carte, dans son conteneur, pour ce qu'une page ne sait pas faire (manifeste.backend). Python : import binome ; @binome.repondre_a(\"calculer\") def calculer(donnees): return … ; JavaScript : import binome from \"binome\" ; binome.repondreA(\"calculer\", (donnees) => …). Puis dans js : await binome.backend.appeler(\"calculer\", donnees). binome.etat, emettre, ecouter, appeler et repondre y marchent comme dans la page ; ce qui doit rester s'écrit dans /donnees. Essaie-le avec backend_carte (docs/back-end.md).") },
                    "manifeste": manifeste,
                    "canevas": { "type": "string", "description": tr!("Le canevas : son id ou son nom (le principal par défaut).") },
                    "x": { "type": "number" },
                    "y": { "type": "number" },
                    "largeur": { "type": "number", "minimum": 20 },
                    "hauteur": { "type": "number", "minimum": 20 }
                }
            }
        }),
        json!({
            "name": "modifier_carte",
            "description": tr!("Modifie une carte par remplacements ciblés : chaque « avant » doit apparaître exactement une fois (dans le champ donné, ou dans html, css, js, rust et backend) et devient « après ». Tout s'applique ou rien. Change aussi le titre, le manifeste, des clés de l'état ou les paramètres de son modèle."),
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": id,
                    "remplacements": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "champ": { "type": "string", "enum": ["html", "css", "js", "rust", "backend"] },
                                "avant": { "type": "string" },
                                "après": { "type": "string" }
                            },
                            // pas-un-texte : le nom du champ
                            "required": ["avant", "après"]
                        }
                    },
                    "titre": { "type": "string" },
                    "manifeste": manifeste,
                    "etat": etat,
                    "parametres": { "type": "object", "description": tr!("Des paramètres du modèle de la carte à changer (null remet le défaut).") },
                    "mettre_a_jour": { "type": "boolean", "description": tr!("Passe la carte à la dernière version de son modèle : son code est remplacé (l'historique garde l'ancien).") }
                },
                "required": ["id"]
            }
        }),
        json!({
            "name": "lire_carte",
            "description": tr!("Lit une carte : titre, place, créateur, manifeste, réseau, erreurs, version, état partagé et code (html, css, js, rust, backend)."),
            "inputSchema": { "type": "object", "properties": { "id": id }, "required": ["id"] }
        }),
        json!({
            "name": "erreurs_carte",
            "description": tr!("Les erreurs de la carte depuis la dernière modification de son code : lieu (js ligne 12…), nombre, message et première ligne de la pile."),
            "inputSchema": { "type": "object", "properties": { "id": id }, "required": ["id"] }
        }),
        json!({
            "name": "historique_carte",
            "description": tr!("Les versions du code d'une carte, la plus récente d'abord : numéro, date, auteur et résumé."),
            "inputSchema": { "type": "object", "properties": { "id": id }, "required": ["id"] }
        }),
        json!({
            "name": "revenir_carte",
            "description": tr!("Remet le code et le manifeste d'une carte à une version de son historique (cela fait une nouvelle version)."),
            "inputSchema": {
                "type": "object",
                "properties": { "id": id, "version": { "type": "integer", "minimum": 1 } },
                "required": ["id", "version"]
            }
        }),
        json!({
            "name": "backend_carte",
            "description": tr!("Le back-end d'une carte : son état et la fin de son journal (ce qu'il affiche). Avec appeler, appelle une de ses fonctions comme la page et rend sa réponse ; avec relancer, le redémarre d'abord."),
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": id,
                    "appeler": { "type": "string", "description": tr!("Le nom de la fonction déclarée par repondre_a / repondreA.") },
                    "donnees": { "description": tr!("Ce qu'elle reçoit (toute valeur JSON).") },
                    "delai": { "type": "integer", "minimum": 100, "maximum": 110000, "default": 30000, "description": tr!("Le temps d'attente, en millisecondes ; préparer le conteneur se compte à part.") },
                    "relancer": { "type": "boolean" }
                },
                "required": ["id"]
            }
        }),
    ]
}

/// Exécute l'outil de carte `name`. `None` si ce n'est pas un outil de carte.
pub(crate) fn call(
    room: &Room,
    agent_id: &str,
    name: &str,
    args: &Value,
) -> Option<Result<String, String>> {
    Some(match name {
        "creer_carte" => creer(room, agent_id, args),
        "modifier_carte" => modifier(room, agent_id, args),
        "lire_carte" => lire(room, agent_id, args),
        "erreurs_carte" => erreurs(room, agent_id, args),
        "historique_carte" => historique(room, agent_id, args),
        "revenir_carte" => revenir(room, agent_id, args),
        _ => return None,
    })
}

fn caller(room: &Room, agent_id: &str) -> Result<Actor, String> {
    room.chat().caller(agent_id).map(|(_, actor)| actor)
}

/// La carte `id`, ou le texte d'erreur à rendre à l'agent.
pub(crate) fn carte_ou_erreur(room: &Room, id: &str) -> Result<Carte, String> {
    room.read(|doc| cartes::lire(doc, id))
        .map_err(|_| tr!("« {id} » n'est pas une carte. Utilise lire_canevas pour voir les ids."))
}

fn manifeste_arg(args: &Value) -> Result<Option<Manifest>, String> {
    match args.get("manifeste") {
        None | Some(Value::Null) => Ok(None),
        Some(v) => Manifest::lire(v).map(Some),
    }
}

/// Le mode du réseau des cartes du projet (sans canevas qui le règle).
fn mode_projet(room: &Room) -> CardNetwork {
    room.chat()
        .effective_project()
        .map_or(CardNetwork::Ask, |e| e.card_network)
}

/// Écrit la marque des couleurs propres d'une carte, d'après son code.
fn marquer_couleurs(doc: &LoroDoc, id: &str, code: &Code) -> binome_core::Result<Vec<String>> {
    let couleurs = cartes::couleurs_en_dur(&code.html, &code.css, &code.js);
    let valeur = (!couleurs.is_empty()).then(|| json!(couleurs));
    cartes::ecrire_valeur(doc, id, "couleursPropres", valeur.as_ref())?;
    Ok(couleurs)
}

/// Ce que la réponse ajoute quand la carte écrit ses propres couleurs.
fn avertir_couleurs(couleurs: &[String]) -> String {
    if couleurs.is_empty() {
        return String::new();
    }
    tr!(
        " Attention : la carte écrit ses propres couleurs ({}) ; prends les jetons de /binome.css (var(--accent-surface), var(--text)…) ou binome.theme.couleur().",
        couleurs.join(", ")
    )
}

/// Ce que la réponse dit des sujets de la carte (voir `guide_echanges`).
fn dire_echanges(room: &Room, id: &str) -> String {
    let conseils = bus::conseils(&room.read(bus::cartes_du_projet), id);
    if conseils.is_empty() {
        return String::new();
    }
    tr!(" Échanges : {}", conseils.join(" "))
}

/// Ce que la réponse dit du module Rust de la carte.
fn dire_rust(room: &Room, id: &str, carte: &Carte) -> String {
    match room.module_rust(id, carte).map(|vu| vu.etat) {
        None => String::new(),
        Some(e) if e.phase == Phase::Compile => {
            tr!(" Son module Rust se compile : tu seras prévenu s'il a des erreurs (lire_carte dit où il en est).").into()
        }
        Some(e) => tr!(" Son module Rust : {}.", e.decrire().trim_end_matches('.')),
    }
}

/// Ce que la réponse dit du back-end de la carte.
fn dire_backend(room: &Room, id: &str, carte: &Carte) -> String {
    let code = !carte.code.backend.trim().is_empty();
    match (room.etat_backend(id), &carte.manifeste.backend) {
        (Some(_), Some(b)) if b.a_son_code() && !code => {
            tr!(" Son manifeste a un back-end, mais le champ backend est vide.").into()
        }
        (Some(e), _) => tr!(" Son back-end : {} (backend_carte).", e.decrire()),
        (None, _) if code => {
            tr!(" Elle a du code de back-end, mais pas de « backend » dans son manifeste : il ne tournera pas.").into()
        }
        (None, _) => String::new(),
    }
}

/// Le temps laissé au démarrage, pour que le tout finisse avant que le pont MCP
/// n'abandonne (120 s).
fn patience(delai: u64) -> std::time::Duration {
    std::time::Duration::from_millis(115_000 - delai)
}

/// `backend_carte` : à part de [`call`], car il attend.
pub(crate) async fn backend(room: &Room, agent_id: &str, args: &Value) -> Result<String, String> {
    let id = text_arg(args, "id")?;
    caller(room, agent_id)?;
    carte_ou_erreur(room, id)?;
    let etat = |room: &Room| {
        room.etat_backend(id).ok_or(tr!(
            "Cette carte n'a pas de back-end : ajoute « backend » à son manifeste."
        ))
    };
    etat(room)?;
    if args["relancer"] == true {
        room.redemarrer_backend(id).await?;
    }
    let mut texte = String::new();
    if let Some(nom) = opt_text_arg(args, "appeler")? {
        let delai = args["delai"].as_u64().unwrap_or(30_000).min(110_000);
        let donnees = args["donnees"].clone();
        let appel = room.appeler_backend(id, nom, donnees, Some(delai), patience(delai));
        let r = appel.await;
        texte = match r {
            Ok(v) => tr!("Réponse de « {nom} » : {}\n", crate::bus::court(&v)),
            Err(e) => tr!("« {nom} » a échoué : {}\n", e.texte()),
        };
    }
    texte.push_str(&tr!("Back-end : {}.\n", etat(room)?.decrire()));
    let journal = room.backends.fin_du_journal(id, 40);
    if journal.is_empty() {
        texte.push_str(tr!("Son journal est vide."));
    } else {
        texte.push_str(&tr!("Fin de son journal :\n{journal}"));
    }
    Ok(texte)
}

/// Ce que la réponse dit du réseau de la carte.
fn dire_reseau(reseau: &Reseau) -> String {
    match reseau {
        Reseau::Aucun => String::new(),
        Reseau::Ferme => {
            tr!(" Le réseau des cartes est fermé sur ce canevas : elle n'y aura pas accès.").into()
        }
        Reseau::Libre(_) => {
            tr!(" Elle a le réseau : ce canevas le donne à toutes ses cartes.").into()
        }
        Reseau::Accorde(o) => tr!(" L'humain lui a accordé le réseau ({}).", o.join(", ")),
        Reseau::Demande(o) => tr!(
            " Elle demande le réseau ({}) : l'humain doit l'accorder.",
            o.join(", ")
        ),
        Reseau::Refuse(o) => tr!(" L'humain lui a refusé le réseau ({}).", o.join(", ")),
    }
}

fn creer(room: &Room, agent_id: &str, args: &Value) -> Result<String, String> {
    if args.get("modele").is_some_and(|m| !m.is_null()) {
        return crate::modeles::creer(room, agent_id, args);
    }
    let titre = text_arg(args, "titre")?;
    let code = Code {
        html: text_arg(args, "html")?.to_string(),
        css: opt_text_arg(args, "css")?.unwrap_or_default().to_string(),
        js: opt_text_arg(args, "js")?.unwrap_or_default().to_string(),
        rust: opt_text_arg(args, "rust")?.unwrap_or_default().to_string(),
        backend: opt_text_arg(args, "backend")?
            .unwrap_or_default()
            .to_string(),
    };
    let canevas = opt_text_arg(args, "canevas")?;
    let (x, y) = (num_arg(args, "x")?, num_arg(args, "y")?);
    let (w, h) = (num_arg(args, "largeur")?, num_arg(args, "hauteur")?);
    check_size(w)?;
    check_size(h)?;
    let manifeste = manifeste_arg(args)?.unwrap_or_default();
    let taille = (w.unwrap_or(cartes::LARGEUR), h.unwrap_or(cartes::HAUTEUR));
    let actor = caller(room, agent_id)?;
    let (canevas, nom, x, y) = room.read(|doc| {
        let canevas = resolve_canvas(doc, canevas)?;
        let (x, y) = place(doc, &canevas, x, y, taille);
        let nom = ops::canvas_name(doc, &canevas).unwrap_or_default();
        Ok::<_, String>((canevas, nom, x, y))
    })?;
    let (id, couleurs) = room
        .edit(&actor, tr!("carte créée"), |doc| {
            let id = cartes::creer(
                doc,
                &canevas,
                (x, y, taille.0, taille.1),
                titre,
                &code,
                &manifeste,
                Some(agent_id),
            )?;
            let couleurs = marquer_couleurs(doc, &id, &code)?;
            Ok((id, couleurs))
        })
        .map_err(|e| tr!("Création impossible : {e}"))?;
    let carte = carte_ou_erreur(room, &id)?;
    Ok(tr!(
        "Carte {id} créée sur « {nom} » en ({}, {}).{}{}{}{}{}{}",
        whole(x),
        whole(y),
        room.read(|doc| avertir_recouvrement(doc, &id)),
        avertir_couleurs(&couleurs),
        dire_reseau(&room.reseau(&carte, mode_projet(room))),
        dire_echanges(room, &id),
        dire_rust(room, &id, &carte),
        dire_backend(room, &id, &carte)
    ))
}

fn modifier(room: &Room, agent_id: &str, args: &Value) -> Result<String, String> {
    let id = text_arg(args, "id")?;
    let donne = |cle: &str| args.get(cle).is_some_and(|v| !v.is_null());
    let autres = ["remplacements", "titre", "manifeste", "etat"]
        .iter()
        .any(|c| donne(c));
    if !autres && !donne("parametres") && args["mettre_a_jour"] != true {
        return Err(tr!(
            "Rien à modifier : donne remplacements, titre, manifeste, etat ou parametres."
        )
        .into());
    }
    let etat = match args.get("etat") {
        None | Some(Value::Null) => None,
        Some(Value::Object(m)) => Some(m),
        Some(_) => {
            return Err(
                tr!("Argument « etat » invalide (objet {{ clé: valeur }} attendu).").into(),
            );
        }
    };
    let remplacements = match args.get("remplacements") {
        None | Some(Value::Null) => None,
        Some(v) => Some(cartes::lire_remplacements(v)?),
    };
    let manifeste = manifeste_arg(args)?;
    let titre = opt_text_arg(args, "titre")?;
    let actor = caller(room, agent_id)?;
    let avant = carte_ou_erreur(room, id)?;
    let (editions, code) = match &remplacements {
        Some(r) => cartes::planifier(&avant.code, r)?,
        None => (Vec::new(), avant.code.clone()),
    };
    // Le modèle d'abord : les remplacements portent sur le code d'avant, donc
    // une mise à jour, qui le remplace, ne se combine pas avec eux.
    if args["mettre_a_jour"] == true && remplacements.is_some() {
        return Err(tr!(
            "Mets d'abord la carte à jour (mettre_a_jour), puis fais tes remplacements."
        )
        .into());
    }
    if let Some(r) = crate::modeles::modifier(room, &actor, id, args) {
        let texte = r?;
        if !autres {
            return Ok(texte);
        }
    }
    let mut resume = Vec::new();
    let champs: Vec<&str> = cartes::Champ::TOUS
        .into_iter()
        .filter(|c| editions.iter().any(|e| e.champ == *c))
        .map(cartes::Champ::nom)
        .collect();
    if !champs.is_empty() {
        resume.push(tr!("remplacements ({})", champs.join(", ")));
    }
    if manifeste.is_some() {
        resume.push(tr!("manifeste").to_string());
    }
    if !resume.is_empty() {
        room.cartes.annoncer(id, &resume.join(", "));
    }
    let couleurs = room
        .edit(&actor, tr!("carte modifiée"), |doc| {
            cartes::editer(doc, id, &editions)?;
            if let Some(m) = &manifeste {
                let mut m = m.clone();
                if args["manifeste"].get("textes").is_none() {
                    m.textes = avant.manifeste.textes.clone();
                }
                cartes::ecrire_valeur(doc, id, "manifeste", Some(&m.json()))?;
            }
            if let Some(t) = titre {
                ops::set_element_text(doc, id, t)?;
            }
            for (cle, valeur) in etat.into_iter().flatten() {
                cartes::ecrire_etat(doc, id, cle, Some(valeur))?;
            }
            marquer_couleurs(doc, id, &code)
        })
        .map_err(|e| tr!("Modification impossible : {e}"));
    // Un résumé que le changement n'a pas consommé ne sert pas plus tard.
    room.cartes.resume(id);
    let couleurs = couleurs?;
    let mut texte = tr!("Carte {id} modifiée.");
    if !editions.is_empty() {
        texte.push_str(&avertir_couleurs(&couleurs));
    }
    if champs.contains(&"backend") || manifeste.is_some() {
        texte.push_str(&dire_backend(room, id, &carte_ou_erreur(room, id)?));
    }
    if champs.contains(&"rust") || manifeste.is_some() {
        let carte = carte_ou_erreur(room, id)?;
        texte.push_str(&dire_rust(room, id, &carte));
    }
    if manifeste.is_some() {
        let carte = carte_ou_erreur(room, id)?;
        texte.push_str(&dire_reseau(&room.reseau(&carte, mode_projet(room))));
        texte.push_str(&dire_echanges(room, id));
    }
    Ok(texte)
}

/// La dernière version d'une carte, si l'historique est actif.
fn derniere_version(room: &Room, id: &str) -> Option<u32> {
    if !historique_actif(room) {
        return None;
    }
    let version = room.journal().last_card_version(id).ok().flatten()?;
    Some(version.info.n)
}

fn historique_actif(room: &Room) -> bool {
    room.chat()
        .effective_project()
        .is_none_or(|e| e.card_history)
}

fn lire(room: &Room, agent_id: &str, args: &Value) -> Result<String, String> {
    let id = text_arg(args, "id")?;
    caller(room, agent_id)?;
    let c = carte_ou_erreur(room, id)?;
    let canevas = room
        .read(|doc| ops::canvas_name(doc, &c.element.canvas))
        .unwrap_or_default();
    let createur = c
        .createur
        .as_deref()
        .map_or(tr!("l'humain").to_string(), |a| room.chat().agent_name(a));
    let e = &c.element;
    let mut manifeste = c.manifeste.json();
    let traduits = cartes::resumer_textes(&mut manifeste);
    let mut texte = tr!(
        "Carte « {} » ({id}) sur « {canevas} » en ({}, {}), {}×{}, créée par {createur}.\nManifeste : {}\nRéseau : {}\n",
        e.text,
        whole(e.x),
        whole(e.y),
        whole(e.w),
        whole(e.h),
        manifeste,
        room.reseau(&c, mode_projet(room)).decrire()
    );
    if let Some(langues) = traduits {
        texte.push_str(&tr!(
            "Textes traduits : {langues} (gardés tant que « manifeste » n'a pas de « textes »)\n"
        ));
    }
    if !c.couleurs.is_empty() {
        texte.push_str(&tr!("Couleurs propres : {}\n", c.couleurs.join(", ")));
    }
    match room.cartes.erreurs(id).len() {
        0 => texte.push_str(tr!("Erreurs : 0\n")),
        n => texte.push_str(&tr!("Erreurs : {n} (erreurs_carte pour le détail)\n")),
    }
    if let Some(n) = derniere_version(room, id) {
        texte.push_str(&tr!("Version : {n} (historique_carte pour les autres)\n"));
    }
    if let Some(vu) = room.module_rust(id, &c) {
        texte.push_str(&tr!("Module Rust : {}\n", vu.etat.decrire()));
    }
    if let Some(e) = room.etat_backend(id) {
        texte.push_str(&tr!("Back-end : {}\n", e.decrire()));
    }
    let modele = crate::modeles::decrire_carte(room, id);
    if let Some((description, _)) = &modele {
        texte.push_str(description);
    }
    // Un croquis se lit en mots : ses points ne disent rien à un agent.
    let etat = crate::croquis::en_mots(room, &c)
        .unwrap_or_else(|| Value::Object(c.etat.clone()).to_string());
    // Le code d'un modèle n'est pas répété : l'agent le lit s'il en a besoin.
    if let Some((_, true)) = modele {
        texte.push_str(&tr!(
            "État : {etat}\nCode : celui du modèle, sans changement (lire_modele avec code pour le lire)."
        ));
        return Ok(texte);
    }
    texte.push_str(&tr!(
        "État : {etat}\n--- html ---\n{}\n--- css ---\n{}\n--- js ---\n{}",
        c.code.html,
        c.code.css,
        c.code.js
    ));
    if !c.code.rust.is_empty() {
        texte.push_str(&format!("\n--- rust ---\n{}", c.code.rust));
    }
    if !c.code.backend.is_empty() {
        texte.push_str(&format!("\n--- backend ---\n{}", c.code.backend));
    }
    Ok(texte)
}

fn erreurs(room: &Room, agent_id: &str, args: &Value) -> Result<String, String> {
    let id = text_arg(args, "id")?;
    caller(room, agent_id)?;
    let carte = carte_ou_erreur(room, id)?;
    let liste = room.cartes.erreurs(id);
    let module = room.module_rust(id, &carte).map(|vu| vu.etat);
    if let Some(m) = module.filter(|m| liste.is_empty() && m.phase != Phase::Prete) {
        return Ok(tr!("Module Rust : {}.", m.decrire()));
    }
    if liste.is_empty() {
        return Ok(tr!("Aucune erreur depuis la dernière modification.").into());
    }
    Ok(liste
        .iter()
        .map(super::Erreur::decrire)
        .collect::<Vec<_>>()
        .join("\n"))
}

/// Une date RFC 3339 en « 2026-12-21 10:04 ».
pub(crate) fn date(at: &str) -> String {
    at.chars()
        .take(16)
        .map(|c| if c == 'T' { ' ' } else { c })
        .collect()
}

fn historique(room: &Room, agent_id: &str, args: &Value) -> Result<String, String> {
    let id = text_arg(args, "id")?;
    caller(room, agent_id)?;
    carte_ou_erreur(room, id)?;
    if !historique_actif(room) {
        return Ok(tr!("Historique désactivé dans les réglages du projet.").into());
    }
    let versions = room
        .journal()
        .card_versions(id)
        .map_err(|e| tr!("Historique illisible : {e}"))?;
    if versions.is_empty() {
        return Ok(tr!("Aucune version.").into());
    }
    Ok(versions
        .iter()
        .map(|v| {
            tr!(
                "- v{}, {}, {} : {}",
                v.n,
                date(&v.at),
                v.actor_name,
                v.summary
            )
        })
        .collect::<Vec<_>>()
        .join("\n"))
}

fn revenir(room: &Room, agent_id: &str, args: &Value) -> Result<String, String> {
    let id = text_arg(args, "id")?;
    let n = args["version"]
        .as_u64()
        .and_then(|n| u32::try_from(n).ok())
        .ok_or(tr!("Argument « version » invalide (entier attendu)."))?;
    let actor = caller(room, agent_id)?;
    carte_ou_erreur(room, id)?;
    retour(room, &actor, id, n)?;
    Ok(tr!("Carte {id} revenue à la version {n}."))
}

/// Remet une carte à sa version `n`, au nom de `actor`.
pub(crate) fn retour(room: &Room, actor: &Actor, id: &str, n: u32) -> Result<(), String> {
    let pas_de_version = || tr!("La carte n'a pas de version {n} : vois historique_carte.");
    let version = room
        .journal()
        .card_version(id, n)
        .ok()
        .flatten()
        .ok_or_else(pas_de_version)?;
    let manifeste = serde_json::from_str::<Value>(&version.manifest)
        .ok()
        .and_then(|v| Manifest::lire(&v).ok())
        .unwrap_or_default();
    let code = Code {
        html: version.html,
        css: version.css,
        js: version.js,
        rust: version.rust,
        backend: version.backend,
    };
    room.cartes.annoncer(id, &tr!("retour à la version {n}"));
    let fait = room
        .edit(actor, &tr!("carte revenue à la version {n}"), |doc| {
            cartes::remettre(doc, id, &code)?;
            cartes::ecrire_valeur(doc, id, "manifeste", Some(&manifeste.json()))?;
            marquer_couleurs(doc, id, &code).map(|_| ())
        })
        .map_err(|e| tr!("Retour impossible : {e}"));
    room.cartes.resume(id);
    fait
}

#[cfg(test)]
mod tests {
    use super::date;

    #[test]
    fn the_manifest_of_the_tools_tells_about_files() {
        let outils = super::tool_list();
        for nom in ["creer_carte", "modifier_carte"] {
            let o = outils.iter().find(|o| o["name"] == nom).unwrap();
            let m = &o["inputSchema"]["properties"]["manifeste"];
            assert!(
                m["description"]
                    .as_str()
                    .unwrap()
                    .contains("fichiers (motifs"),
                "{nom}"
            );
            for cle in ["fichiers", "fichiersEcrits"] {
                assert_eq!(m["properties"][cle]["type"], "array", "{nom} {cle}");
            }
        }
    }

    #[test]
    fn a_call_ends_before_the_bridge_gives_up() {
        let en_ms = |delai| super::patience(delai).as_millis();
        assert_eq!((en_ms(0), en_ms(110_000)), (115_000, 5_000));
    }

    #[test]
    fn a_date_is_shown_to_the_minute_with_a_space() {
        assert_eq!(date("2026-12-21T10:04:33.123Z"), "2026-12-21 10:04");
        assert_eq!(date("2026"), "2026");
    }
}
