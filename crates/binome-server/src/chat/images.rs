//! Les images jointes aux messages, côté conversation : ce qui part au
//! harness, et ce que le fil dit de celles qui ne sont pas transmises (voir
//! `docs/captures.md`).

use base64::Engine as _;
use binome_agents::{AgentStatus as HarnessStatus, Block};
use binome_core::Actor;
use binome_core::protocol::{ChatMessage, ImageRef, MessageStatus, ServerMsg};
use binome_langue::{tr, trn};

use super::{Inner, Instance, Runtime, new_message};

/// Ce que compte une image dans l'estimation du contexte, en caractères : une
/// image d'écran vaut environ 1 500 jetons.
const CARACTERES_PAR_IMAGE: usize = 6000;

/// Un prompt prêt à partir, et les images qui n'y sont pas.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Envoi {
    pub blocs: Vec<Block>,
    /// Les noms des images que le harness n'accepte pas.
    pub refusees: Vec<String>,
    /// Les noms des images illisibles sur le disque.
    pub illisibles: Vec<String>,
}

impl Envoi {
    /// Le poids des images envoyées dans l'estimation du contexte.
    pub fn caracteres(&self) -> usize {
        let images = self
            .blocs
            .iter()
            .filter(|b| matches!(b, Block::Image { .. }));
        images.count() * CARACTERES_PAR_IMAGE
    }
}

pub(super) fn noms(images: &[ImageRef]) -> String {
    let noms: Vec<&str> = images.iter().map(|i| i.name.as_str()).collect();
    noms.join(", ")
}

/// Les blocs d'un prompt : chaque texte de `textes`, et après celui d'un
/// message de `lot` ses images. Les textes du lot sont les derniers ; ceux
/// d'avant sont la consigne. `nommer` ajoute au texte le nom des images (pas
/// à une commande du harness, qui part telle quelle).
pub(super) fn composer(
    textes: &[String],
    lot: &[ChatMessage],
    accepte: bool,
    nommer: bool,
    lire: impl Fn(&str) -> Option<Vec<u8>>,
) -> Envoi {
    let consigne = textes.len().saturating_sub(lot.len());
    let mut envoi = Envoi::default();
    for (i, texte) in textes.iter().enumerate() {
        let message = i.checked_sub(consigne).and_then(|n| lot.get(n));
        let images = message.map(|m| m.images.as_slice()).unwrap_or_default();
        let mut texte = texte.clone();
        if nommer && !images.is_empty() {
            let quoi = if accepte {
                tr!("Images jointes")
            } else {
                tr!("Images jointes que tu ne peux pas voir (ton harness n'accepte pas les images)")
            };
            texte.push_str(&tr!("\n\n{quoi} : {}", noms(images)));
        }
        envoi.blocs.push(Block::Text(texte));
        for image in images {
            if !accepte {
                envoi.refusees.push(image.name.clone());
                continue;
            }
            match lire(&image.id) {
                Some(octets) => envoi.blocs.push(Block::Image {
                    mime: image.mime.clone(),
                    data: base64::engine::general_purpose::STANDARD.encode(octets),
                }),
                None => envoi.illisibles.push(image.name.clone()),
            }
        }
    }
    envoi
}

/// Ce que dit le fil quand un agent ne lit pas les images ; `autres` : les
/// agents du projet qui les lisent.
fn avis_refus(agent: &str, images: &[String], autres: &[String]) -> String {
    let mut texte = tr!(
        "Images non transmises à « {agent} » : {}. Cet agent ne lit pas les images, il a reçu le texte seul.",
        images.join(", ")
    );
    if !autres.is_empty() {
        texte.push_str(&tr!(" Dans ce projet, les lisent : {}.", autres.join(", ")));
    }
    texte
}

/// Un message porte au plus le nombre d'images réglé.
fn sous_la_limite(nombre: usize, max: usize) -> Result<(), String> {
    if nombre > max {
        return Err(trn!(
            max,
            "Message non envoyé : {n} image au plus par message (réglage « Images par message »).",
            "Message non envoyé : {n} images au plus par message (réglage « Images par message »)."
        ));
    }
    Ok(())
}

impl Inner {
    /// Vérifie les images d'un message de l'humain : au plus le nombre réglé,
    /// et toutes présentes. Le type et la taille viennent du disque.
    pub(super) fn verifier_images(&self, images: &[ImageRef]) -> Result<Vec<ImageRef>, String> {
        let max = self
            .store
            .project(&self.project_id)
            .map(|p| self.effective(&p, None).image_max_count as usize)
            .unwrap_or_default();
        sous_la_limite(images.len(), max)?;
        images
            .iter()
            .map(|i| {
                self.store.verifier_image(&self.project_id, i).map_err(|_| {
                    tr!(
                        "Message non envoyé : l'image « {} » est introuvable. Joins-la de nouveau.",
                        i.name
                    )
                })
            })
            .collect()
    }

    /// Compose le prompt d'un lot et dit dans le canal ce qui n'est pas parti.
    pub(super) async fn envoi(
        self: &std::sync::Arc<Self>,
        agent_id: &str,
        agent: &str,
        textes: &[String],
        lot: &[ChatMessage],
        accepte: bool,
        nommer: bool,
    ) -> Envoi {
        let envoi = composer(textes, lot, accepte, nommer, |id| {
            let lue = self.store.lire_image(&self.project_id, id).ok()?;
            Some(lue.0)
        });
        let canal = lot.first().map_or(super::MAIN_CHANNEL, |m| &m.channel);
        let mut avis = Vec::new();
        if !envoi.refusees.is_empty() {
            let autres = self.lisent_les_images(agent_id).await;
            avis.push(avis_refus(agent, &envoi.refusees, &autres));
        }
        if !envoi.illisibles.is_empty() {
            avis.push(tr!(
                "Images introuvables dans le projet, non transmises à « {agent} » : {}.",
                envoi.illisibles.join(", ")
            ));
        }
        if !avis.is_empty() {
            let _st = self.state.lock().unwrap();
            for texte in avis {
                self.avis_canal(canal, &texte);
            }
        }
        envoi
    }

    /// Un message de Binome dans un canal, qui ne réveille personne.
    /// L'appelant tient le verrou d'état.
    pub(super) fn avis_canal(&self, canal: &str, texte: &str) {
        self.publish(&mut new_message(
            &Actor::system(),
            canal,
            texte,
            MessageStatus::Done,
        ));
    }

    /// Les noms des autres agents du projet dont le harness lit les images,
    /// d'après sa poignée de main.
    async fn lisent_les_images(&self, sauf: &str) -> Vec<String> {
        let decouverte = self.agents.snapshot().await;
        let lit = |harness: &str| {
            decouverte.agents.iter().any(|h| {
                h.id == harness
                    && h.enabled
                    && matches!(&h.status, HarnessStatus::Ready { handshake } if handshake.accepts_images())
            })
        };
        self.store
            .project(&self.project_id)
            .map(|p| p.agents)
            .unwrap_or_default()
            .into_iter()
            .filter(|a| a.id != sauf && lit(&a.harness))
            .map(|a| a.name)
            .collect()
    }

    /// Retient et annonce ce que dit la session d'un agent (`None` : plus de
    /// session, on ne sait pas).
    pub(super) fn annoncer_images(&self, qui: &Instance, rt: &mut Runtime, images: Option<bool>) {
        if std::mem::replace(&mut rt.images, images) != images {
            self.emit(&ServerMsg::AgentImages {
                agent_id: qui.to_string(),
                thread: qui.fil().to_string(),
                images,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_carries_at_most_the_chosen_number_of_images() {
        assert_eq!(sous_la_limite(0, 1), Ok(()));
        assert_eq!(sous_la_limite(1, 1), Ok(()));
        let refus = |n, max| sous_la_limite(n, max).unwrap_err();
        assert!(refus(2, 1).contains(" 1 image au plus"));
        assert!(refus(3, 2).contains(" 2 images au plus"));
    }

    fn image(id: &str) -> ImageRef {
        ImageRef {
            id: id.into(),
            name: format!("{id}.png"),
            mime: "image/png".into(),
            size: 1,
        }
    }

    fn message(images: &[&str]) -> ChatMessage {
        let mut m = new_message(&Actor::system(), "fil", "x", MessageStatus::Done);
        m.images = images.iter().map(|i| image(i)).collect();
        m
    }

    fn textes(t: &[&str]) -> Vec<String> {
        t.iter().map(|t| t.to_string()).collect()
    }

    fn texte(t: &str) -> Block {
        Block::Text(t.into())
    }

    fn bloc(data: &str) -> Block {
        Block::Image {
            mime: "image/png".into(),
            data: data.into(),
        }
    }

    /// « perdue » n'est plus sur le disque.
    fn lire(id: &str) -> Option<Vec<u8>> {
        (id != "perdue").then(|| id.as_bytes().to_vec())
    }

    #[test]
    fn each_image_follows_the_text_of_its_message() {
        let e = composer(
            &textes(&["consigne", "un", "deux", "trois"]),
            &[
                message(&["a", "b"]),
                message(&[]),
                message(&["perdue", "c"]),
            ],
            true,
            true,
            lire,
        );
        assert_eq!(
            e.blocs,
            [
                texte("consigne"),
                texte("un\n\nImages jointes : a.png, b.png"),
                bloc("YQ=="),
                bloc("Yg=="),
                texte("deux"),
                texte("trois\n\nImages jointes : perdue.png, c.png"),
                bloc("Yw=="),
            ]
        );
        assert_eq!(e.illisibles, ["perdue.png"]);
        assert!(e.refusees.is_empty());
        assert_eq!(e.caracteres(), 18_000);
    }

    #[test]
    fn a_harness_command_leaves_as_is_with_its_images() {
        let e = composer(&textes(&["/revue"]), &[message(&["a"])], true, false, lire);
        assert_eq!(e.blocs, [texte("/revue"), bloc("YQ==")]);
    }

    #[test]
    fn a_harness_without_vision_gets_no_image_and_every_name_is_reported() {
        let e = composer(
            &textes(&["un", "deux"]),
            &[message(&["a"]), message(&["perdue"])],
            false,
            true,
            lire,
        );
        assert!(e.blocs.iter().all(|b| matches!(b, Block::Text(_))));
        assert_eq!(e.refusees, ["a.png", "perdue.png"]);
        assert_eq!(e.caracteres(), 0);
    }

    #[test]
    fn the_notice_names_the_agents_that_read_images() {
        let images = textes(&["a.png"]);
        let seul = avis_refus("X", &images, &[]);
        assert!(seul.ends_with("il a reçu le texte seul."), "{seul}");
        let avec = avis_refus("X", &images, &textes(&["Y", "Z"]));
        assert!(
            avec.ends_with("Dans ce projet, les lisent : Y, Z."),
            "{avec}"
        );
    }
}
