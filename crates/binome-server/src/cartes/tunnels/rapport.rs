//! Ce qu'un essai de carte (`essayer_carte`) dit de ses tunnels.

use binome_core::cartes::Carte;
use binome_langue::{tr, trn};

use super::{Cote, Passage, Passages};

/// Une ligne par tunnel déclaré : ce qui y est passé entre `avant` et `apres`,
/// ou ce qui manque pour qu'il serve.
pub(crate) fn rapport(cartes: &[Carte], avant: &Passages, apres: &Passages) -> Vec<String> {
    let mut lignes = Vec::new();
    for c in cartes {
        for t in &c.manifeste.tunnels {
            let depuis = |cote| {
                let cle = (c.element.id.clone(), t.nom.clone(), cote);
                let lire = |p: &Passages| p.get(&cle).cloned().unwrap_or_default();
                let (a, b) = (lire(avant), lire(apres));
                Passage {
                    ouvert: b.ouvert - a.ouvert,
                    relie: b.relie - a.relie,
                    messages: b.messages - a.messages,
                    octets: b.octets - a.octets,
                }
            };
            let (page, fond) = (depuis(Cote::Page), depuis(Cote::BackEnd));
            let dit = if page.ouvert == 0 {
                tr!("la page ne l'a pas ouvert (binome.tunnel)").to_string()
            } else if page.relie == 0 {
                tr!("ouvert par la page, mais personne n'était en face").to_string()
            } else {
                match fond.messages {
                    0 => tr!("la page a envoyé {}", envoi(&page)),
                    _ => tr!(
                        "la page a envoyé {}, son back-end {}",
                        envoi(&page),
                        envoi(&fond)
                    ),
                }
            };
            lignes.push(format!(
                "- « {} », {} ({}) : {dit}",
                c.element.text.trim(),
                t.nom,
                t.mode.nom()
            ));
        }
    }
    lignes
}

/// « 1 message (12 octets) », « 40 messages (2048 Kio) ».
fn envoi(p: &Passage) -> String {
    let taille = match p.octets {
        n @ 0..=9999 => tr!("{n} octets"),
        n => tr!("{} Kio", n / 1024),
    };
    trn!(
        p.messages,
        "{n} message ({taille})",
        "{n} messages ({taille})"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use binome_core::cartes::{Code, Manifest, creer, lire};
    use binome_core::loro::LoroDoc;
    use serde_json::json;

    #[test]
    fn each_tunnel_says_what_went_through_or_what_is_missing() {
        let doc = LoroDoc::new();
        binome_core::ops::init_project(&doc, "p").unwrap();
        let v =
            json!({ "tunnels": { "a": "complet", "b": "direct", "c": "direct", "d": "direct" } });
        let m = Manifest::lire(&v).unwrap();
        let place = (0.0, 0.0, 9.0, 9.0);
        let id = creer(&doc, "root", place, " C ", &Code::default(), &m, None).unwrap();
        let cartes = [lire(&doc, &id).unwrap()];
        let p = |ouvert, relie, messages, octets| Passage {
            ouvert,
            relie,
            messages,
            octets,
        };
        let passages = |liste: &[(&str, Cote, Passage)]| -> Passages {
            let cle = |nom: &str, cote| (id.clone(), nom.to_string(), cote);
            let entrees = liste.iter().map(|(n, c, p)| (cle(n, *c), p.clone()));
            entrees.collect()
        };
        use Cote::*;
        // Ce qui date d'avant l'essai ne compte pas.
        let avant = passages(&[
            ("a", Page, p(1, 1, 5, 50)),
            ("a", BackEnd, p(1, 1, 1, 1)),
            ("b", Page, p(1, 1, 0, 0)),
            ("c", Page, p(1, 1, 1, 1)),
            ("d", BackEnd, p(1, 1, 7, 7)),
        ]);
        let apres = passages(&[
            ("a", Page, p(2, 3, 6, 60)),
            ("a", BackEnd, p(1, 1, 41, 40961)),
            ("b", Page, p(2, 1, 0, 0)),
            ("c", Page, p(1, 1, 1, 1)),
            ("d", Page, p(1, 1, 2, 9999)),
            ("d", BackEnd, p(1, 2, 7, 7)),
        ]);
        assert_eq!(
            rapport(&cartes, &avant, &apres),
            [
                "- « C », a (complet) : la page a envoyé 1 message (10 octets), son back-end 40 messages (40 Kio)",
                "- « C », b (direct) : ouvert par la page, mais personne n'était en face",
                "- « C », c (direct) : la page ne l'a pas ouvert (binome.tunnel)",
                "- « C », d (direct) : la page a envoyé 2 messages (9999 octets)",
            ]
        );
        let k = p(1, 1, 2, 10_000);
        assert_eq!(envoi(&k), "2 messages (9 Kio)");
    }
}
