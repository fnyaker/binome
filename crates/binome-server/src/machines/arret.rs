//! « J'éteins mon PC » (`docs/eteindre.md`) : une machine reliée rend tout ce
//! qu'elle a, sans jamais attendre la fin d'un tour. Rien de neuf n'y part, ses
//! conteneurs se figent, chaque dossier fait un dernier échange, puis tout s'y
//! arrête. Les tours coupés reprennent ailleurs (`chat/pannes.rs`).

use std::sync::Arc;
use std::time::Duration;

use binome_connecteur::Machine;
use binome_distant::{Gel, Trame};
use binome_langue::{tr, trn};
use binome_miroir::Echange;
use binome_partage::{Motif, Reunion};
use futures_util::future::BoxFuture;
use serde::Serialize;
use time::OffsetDateTime;
use tokio::io::AsyncWrite;
use tokio::sync::{mpsc, watch};
use tokio_util::sync::CancellationToken;

use super::miroirs::Distance;
use crate::AppState;

/// Ce qu'on montre au plus des fichiers restés sur un PC, par projet.
const MAX_FICHIERS: usize = 20;
/// Le temps que ses conteneurs s'arrêtent, avant de le dire quand même éteignable.
const VIDER: Duration = Duration::from_secs(30);

/// Où en est l'arrêt d'une machine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Etat {
    pub(crate) etape: Etape,
    /// Le projet dont le dossier s'échange, et combien sont faits.
    pub(crate) projet: Option<String>,
    pub(crate) faits: usize,
    pub(crate) total: usize,
    /// Le début de cette étape : un envoi trop long se voit.
    #[serde(with = "time::serde::rfc3339")]
    pub(crate) depuis: OffsetDateTime,
    /// Ce qui reste sur ce PC, et pourquoi.
    pub(crate) restes: Vec<Reste>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", tag = "genre", content = "raison")]
pub(crate) enum Etape {
    EnCours,
    /// Il faut choisir : recommencer, arrêter quand même, ou y renoncer.
    Bloque(String),
    /// Le PC peut s'éteindre.
    Pret,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Reste {
    pub(crate) projet: String,
    pub(crate) raison: String,
    /// Les premiers.
    pub(crate) fichiers: Vec<String>,
    pub(crate) nombre: usize,
}

impl Reste {
    fn nouveau(projet: &str, raison: &str, fichiers: &[String]) -> Self {
        Reste {
            projet: projet.into(),
            raison: raison.into(),
            nombre: fichiers.len(),
            fichiers: fichiers[..fichiers.len().min(MAX_FICHIERS)].to_vec(),
        }
    }

    /// Une ligne pour le terminal du PC.
    fn dit(&self) -> String {
        let mut texte = format!("{} : {}", self.projet, self.raison);
        if self.nombre > 0 {
            let fichiers = self.fichiers.join(", ");
            let dits = match self.nombre - self.fichiers.len() {
                0 => fichiers,
                autres => trn!(
                    autres,
                    "{fichiers} et {n} autre",
                    "{fichiers} et {n} autres"
                ),
            };
            texte.push_str(&format!(" ({dits})"));
        }
        texte
    }
}

/// L'arrêt demandé d'une machine, jusqu'à son départ ou au renoncement.
pub(crate) struct Arret {
    etat: watch::Sender<Etat>,
    /// `true` : arrêter quand même.
    ordres: mpsc::UnboundedSender<bool>,
    pub(super) fin: CancellationToken,
}

impl Arret {
    pub(super) fn nouveau() -> (Arc<Self>, mpsc::UnboundedReceiver<bool>) {
        let (ordres, recus) = mpsc::unbounded_channel();
        let etat = Etat {
            etape: Etape::EnCours,
            projet: None,
            faits: 0,
            total: 0,
            depuis: OffsetDateTime::now_utc(),
            restes: vec![],
        };
        let arret = Arret {
            etat: watch::Sender::new(etat),
            ordres,
            fin: CancellationToken::new(),
        };
        (Arc::new(arret), recus)
    }

    pub(crate) fn etat(&self) -> Etat {
        self.etat.borrow().clone()
    }

    /// Recommencer ce qui a échoué ou, `quand_meme`, s'en passer.
    pub(crate) fn insister(&self, quand_meme: bool) {
        let bloque = matches!(self.etat.borrow().etape, Etape::Bloque(_));
        if bloque {
            self.passer(Etape::EnCours);
        }
        if bloque || quand_meme {
            let _ = self.ordres.send(quand_meme);
        }
    }

    fn passer(&self, etape: Etape) {
        self.etat.send_modify(|e| {
            e.etape = etape;
            e.depuis = OffsetDateTime::now_utc();
        });
    }

    /// Fait `quoi` jusqu'à ce que ça marche, ou que l'humain s'en passe (`None`).
    async fn obtenir<'a, T>(
        &self,
        ordres: &mut mpsc::UnboundedReceiver<bool>,
        quoi: impl Fn() -> BoxFuture<'a, Result<T, String>>,
    ) -> Option<T> {
        loop {
            self.passer(Etape::EnCours);
            let fait = tokio::select! {
                fait = quoi() => fait,
                Some(true) = ordres.recv() => return None,
            };
            match fait {
                Ok(t) => return Some(t),
                Err(raison) => self.passer(Etape::Bloque(raison)),
            }
            if ordres.recv().await != Some(false) {
                self.passer(Etape::EnCours);
                return None;
            }
        }
    }

    /// Vide la machine. Ses conteneurs restent figés tant que ce qui est rendu
    /// n'est pas lâché : rien ne s'y écrit après le dernier échange.
    pub(super) async fn vider(
        &self,
        s: &AppState,
        machine: &Machine,
        ordres: &mut mpsc::UnboundedReceiver<bool>,
    ) -> Vec<Gel> {
        let projets = s.machines().travaux(&machine.nom);
        self.etat.send_modify(|e| e.total = projets.len());
        let mut gels = Vec::new();
        for (id, travaux) in projets {
            let nom = s.store().project(&id).map_or(id.clone(), |p| p.name);
            self.etat.send_modify(|e| e.projet = Some(nom.clone()));
            let chez = &travaux[0];
            match self.obtenir(ordres, || Box::pin(chez.chez.geler())).await {
                Some(gel) => gels.push(gel),
                // Faute de les figer, on les arrête avant l'échange.
                None => {
                    arreter(&travaux);
                    libre(|| chez.chez.occupe()).await;
                }
            }
            let echange = || -> BoxFuture<'_, Result<Echange, String>> {
                Box::pin(async {
                    let secrets = match s.room_prete(&id).await {
                        Ok(room) => room.chat().secrets(),
                        Err(_) => return Err(tr!("ce projet ne s'ouvre plus").into()),
                    };
                    chez.dernier("Binome", secrets).await
                })
            };
            let fait = self.obtenir(ordres, echange).await;
            let restes = match &fait {
                Some(e) => restes(&nom, e),
                None => vec![Reste::nouveau(
                    &nom,
                    tr!(
                        "le dernier envoi n'a pas fini : ce travail reviendra quand ce PC sera rallumé"
                    ),
                    &[],
                )],
            };
            for t in &travaux {
                t.rendre(fait.is_some());
            }
            arreter(&travaux);
            self.etat.send_modify(|e| {
                e.faits += 1;
                e.restes.extend(restes);
            });
        }
        libre(|| s.machines().comptoir.occupe(&machine.id)).await;
        self.etat.send_modify(|e| e.projet = None);
        self.passer(Etape::Pret);
        gels
    }

    /// Raconte l'arrêt au PC qui l'a demandé, jusqu'à ce qu'il puisse s'éteindre.
    pub(super) async fn raconter(
        &self,
        flux: &mut (impl AsyncWrite + Unpin),
    ) -> std::io::Result<()> {
        let mut etat = self.etat.subscribe();
        let mut dit = String::new();
        loop {
            let vu = etat.borrow_and_update().clone();
            match &vu.etape {
                Etape::EnCours => {
                    let Some(projet) = &vu.projet else {
                        if etat.changed().await.is_err() {
                            return Ok(());
                        }
                        continue;
                    };
                    let ligne = tr!(
                        "Dernier envoi du projet « {projet} » ({} sur {})…",
                        vu.faits + 1,
                        vu.total
                    );
                    if vu.faits < vu.total && ligne != dit {
                        Trame::Etape(ligne.clone()).ecrire(flux).await?;
                        dit = ligne;
                    }
                }
                Etape::Bloque(raison) => return Trame::Refus(raison.clone()).ecrire(flux).await,
                Etape::Pret => {
                    for r in &vu.restes {
                        let ligne = tr!("Reste sur ce PC : {}", r.dit());
                        Trame::Etape(ligne).ecrire(flux).await?;
                    }
                    return Trame::Fin(0).ecrire(flux).await;
                }
            }
            tokio::select! {
                change = etat.changed() => if change.is_err() { return Ok(()) },
                () = self.fin.cancelled() => {
                    let dit = tr!("Arrêt annulé depuis Binome : ce PC continue à travailler.");
                    return Trame::Refus(dit.into()).ecrire(flux).await;
                }
            }
        }
    }
}

fn arreter(travaux: &[Arc<Distance>]) {
    for t in travaux {
        t.chez.arreter();
    }
}

/// Attend que des conteneurs arrêtés soient retirés, [`VIDER`] au plus.
async fn libre(occupe: impl Fn() -> bool) {
    let vide = async {
        while occupe() {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    };
    let _ = tokio::time::timeout(VIDER, vide).await;
}

/// Ce que ce dernier échange a laissé sur le PC.
fn restes(projet: &str, fait: &Echange) -> Vec<Reste> {
    let mut restes = Vec::new();
    let conflits = match &fait.reunion {
        Reunion::Rien | Reunion::Faite(_) => vec![],
        Reunion::Conflits(c) => [&c.marques[..], &c.gardes[..]].concat(),
        Reunion::Marques(chemins) => chemins.clone(),
    };
    if !conflits.is_empty() {
        restes.push(Reste::nouveau(
            projet,
            tr!("ce travail touche aux mêmes endroits que des changements faits ailleurs, et attend d'être mélangé à la main"),
            &conflits,
        ));
    }
    let ecarts = fait.ecarts.iter().filter(|e| e.motif != Motif::Ignore);
    let ecarts: Vec<String> = ecarts.map(|e| e.chemin.clone()).collect();
    if !ecarts.is_empty() {
        restes.push(Reste::nouveau(
            projet,
            tr!("trop gros, secrets, ou d'un genre qui ne se partage pas"),
            &ecarts,
        ));
    }
    if !fait.remis.is_empty() {
        restes.push(Reste::nouveau(
            projet,
            tr!("changeaient encore pendant l'envoi"),
            &fait.remis,
        ));
    }
    restes
}

#[cfg(test)]
mod tests {
    use super::*;
    use binome_partage::{Conflits, Ecart};
    use std::sync::Mutex;

    /// Rien de tout cela n'attend vraiment.
    const DELAI: Duration = Duration::from_secs(5);

    fn textes(l: &[&str]) -> Vec<String> {
        l.iter().map(|t| t.to_string()).collect()
    }

    fn echange(reunion: Reunion, ecarts: &[(&str, Motif)], remis: &[&str]) -> Echange {
        let ecart = |(chemin, motif): &(&str, Motif)| Ecart {
            chemin: chemin.to_string(),
            motif: *motif,
        };
        Echange {
            reunion,
            portes: vec![],
            ecarts: ecarts.iter().map(ecart).collect(),
            remis: textes(remis),
        }
    }

    #[test]
    fn ce_qui_reste_sur_le_pc_se_dit_avec_sa_raison() {
        let dit = |e: Echange| {
            let restes = restes("Site", &e);
            restes.iter().map(Reste::dit).collect::<Vec<_>>().join("\n")
        };
        let ignore = [("node_modules", Motif::Ignore)];
        assert_eq!(dit(echange(Reunion::Rien, &ignore, &[])), "");
        assert_eq!(dit(echange(Reunion::Faite(textes(&["a"])), &[], &[])), "");
        let gros = [("film.mov", Motif::TropGros), ("tmp", Motif::Ignore)];
        let vu = dit(echange(Reunion::Rien, &gros, &["journal"]));
        assert_eq!(
            vu,
            "Site : trop gros, secrets, ou d'un genre qui ne se partage pas (film.mov)\n\
             Site : changeaient encore pendant l'envoi (journal)"
        );
        let conflits = Reunion::Conflits(Conflits {
            marques: textes(&["a"]),
            gardes: textes(&["b.png"]),
        });
        for (reunion, fichiers) in [
            (conflits, "(a, b.png)"),
            (Reunion::Marques(textes(&["c"])), "(c)"),
        ] {
            let vu = dit(echange(reunion, &[], &[]));
            assert!(
                vu.contains("aux mêmes endroits") && vu.ends_with(fichiers),
                "{vu}"
            );
        }
        let noms: Vec<String> = (0..23).map(|i| i.to_string()).collect();
        let r = Reste::nouveau("Site", "gros", &noms);
        assert_eq!((r.fichiers.len(), r.nombre), (20, 23));
        assert!(r.dit().ends_with(", 19 et 3 autres)"));
        assert_eq!(Reste::nouveau("Site", "gros", &[]).dit(), "Site : gros");
        assert!(
            !Reste::nouveau("Site", "gros", &noms[..20])
                .dit()
                .contains("autres")
        );
    }

    /// Ce que lit le PC qui a demandé son arrêt, mot à mot.
    #[tokio::test]
    async fn le_pc_lit_chaque_etape_une_seule_fois() {
        let essai = tokio::time::timeout(DELAI, chaque_etape_est_lue());
        essai.await.expect("le PC lit jusqu'au bout");
    }

    async fn chaque_etape_est_lue() {
        let raconter = async |arret: Arc<Arret>, ordres: fn(&Arret, usize) -> bool| {
            let (mut ici, mut la_bas) = tokio::io::duplex(4096);
            let conte = arret.clone();
            let conte = tokio::spawn(async move { conte.raconter(&mut ici).await });
            let mut lu = Vec::new();
            // Chaque état est vu avant le suivant.
            for n in 0.. {
                tokio::task::yield_now().await;
                if !ordres(&arret, n) {
                    break;
                }
            }
            while let Some(t) = Trame::lire(&mut la_bas).await.unwrap() {
                lu.push(t);
            }
            conte.await.unwrap().unwrap();
            lu
        };
        fn projet(a: &Arret, nom: &str, faits: usize, total: usize) {
            a.etat.send_modify(|e| {
                (e.projet, e.faits, e.total) = (Some(nom.into()), faits, total);
            });
        }
        let etape = |t: &str| Trame::Etape(t.into());

        let lu = raconter(Arret::nouveau().0, |a, n| {
            match n {
                0 => projet(a, "Site", 0, 2),
                // Le même, relu parce qu'autre chose a changé.
                1 => a.passer(Etape::EnCours),
                2 => projet(a, "Appli", 1, 2),
                // Entre le dernier envoi et la fin.
                3 => projet(a, "Appli", 2, 2),
                4 => a.etat.send_modify(|e| {
                    e.restes = vec![Reste::nouveau("Site", "gros", &[])];
                    e.etape = Etape::Pret;
                }),
                _ => return false,
            }
            true
        });
        let lu = lu.await;
        assert_eq!(
            lu,
            [
                etape("Dernier envoi du projet « Site » (1 sur 2)…"),
                etape("Dernier envoi du projet « Appli » (2 sur 2)…"),
                etape("Reste sur ce PC : Site : gros"),
                Trame::Fin(0),
            ]
        );

        let bloque = raconter(Arret::nouveau().0, |a, _| {
            a.passer(Etape::Bloque("non".into()));
            false
        });
        assert_eq!(bloque.await, [Trame::Refus("non".into())]);
        let annule = raconter(Arret::nouveau().0, |a, n| {
            projet(a, "Site", 0, 1);
            if n == 1 {
                a.fin.cancel();
            }
            n < 1
        });
        let lu = annule.await;
        assert!(
            matches!(&lu[1..], [Trame::Refus(t)] if t.contains("annulé")),
            "{lu:?}"
        );
    }

    /// Ce qui échoue attend l'humain : il réessaie, ou s'en passe.
    #[tokio::test]
    async fn ce_qui_bloque_attend_un_ordre() {
        let essai = tokio::time::timeout(DELAI, un_ordre_debloque());
        essai.await.expect("un ordre débloque");
    }

    async fn un_ordre_debloque() {
        let (arret, mut ordres) = Arret::nouveau();
        // Rien ne bloque encore : réessayer n'a pas de sens, et ne compte pas.
        arret.insister(false);
        let essais = Mutex::new(0);
        let quoi = || -> BoxFuture<'_, Result<i32, String>> {
            Box::pin(async {
                let mut n = essais.lock().unwrap();
                *n += 1;
                if *n < 3 {
                    Err(format!("non {n}"))
                } else {
                    Ok(*n)
                }
            })
        };
        let mut etat = arret.etat.subscribe();
        let mut bloque = async |raison: &str| {
            let voulu = Etape::Bloque(raison.into());
            etat.wait_for(|e| e.etape == voulu).await.unwrap();
        };
        let insister = async {
            bloque("non 1").await;
            arret.insister(false);
            // Qui le relit aussitôt ne reçoit pas l'ancien refus.
            assert_eq!(arret.etat().etape, Etape::EnCours);
            bloque("non 2").await;
            arret.insister(false);
        };
        let (fait, ()) = tokio::join!(arret.obtenir(&mut ordres, quoi), insister);
        assert_eq!(fait, Some(3));

        // S'en passer, bloqué ou pendant une étape qui traîne.
        *essais.lock().unwrap() = 0;
        let (fait, ()) = tokio::join!(arret.obtenir(&mut ordres, quoi), async {
            bloque("non 1").await;
            arret.insister(true);
        });
        assert_eq!((fait, *essais.lock().unwrap()), (None, 1));
        assert_eq!(arret.etat().etape, Etape::EnCours);
        let traine = || -> BoxFuture<'_, Result<(), String>> { Box::pin(std::future::pending()) };
        arret.insister(true);
        assert_eq!(arret.obtenir(&mut ordres, traine).await, None);
    }
}
