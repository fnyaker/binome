//! La chaleur dans une plaque mince : différences finies explicites, en deux
//! dimensions, avec des sources et l'échange avec l'air sur les deux faces.

use binome::{Json, objet};
use std::cell::RefCell;

struct Plaque {
    colonnes: usize,
    lignes: usize,
    /// Le côté d'une maille, en mètres.
    maille: f64,
    /// Le pas de temps, en secondes.
    dt: f64,
    ambiante: f64,
    /// Ce que passe une maille à sa voisine en un pas (sans unité).
    conduction: f64,
    /// Ce qu'elle perd dans l'air en un pas (sans unité).
    perte: f64,
    /// Ce que les sources ajoutent à chaque maille en un pas, en kelvins.
    apport: Vec<f64>,
    temperatures: Vec<f64>,
    suivantes: Vec<f64>,
    temps: f64,
    /// Le plus grand changement du dernier pas, en kelvins par seconde.
    vitesse: f64,
}

thread_local! {
    static PLAQUE: RefCell<Option<Plaque>> = const { RefCell::new(None) };
}

/// La grille ne dépasse pas ce nombre de mailles sur son grand côté.
const MAILLES: f64 = 96.0;

fn positif(e: &Json, nom: &str) -> f64 {
    match e[nom].nombre() {
        Some(v) if v > 0.0 => v,
        _ => panic!("« {nom} » doit être un nombre positif"),
    }
}

/// Prépare la plaque. Une plaque de même grille garde ses températures, sauf
/// avec `neuve` : on déplace une source sans tout refroidir.
fn preparer(e: Json) -> Json {
    let (largeur, hauteur) = (positif(&e, "largeur") / 1e3, positif(&e, "hauteur") / 1e3);
    let epaisseur = positif(&e, "epaisseur") / 1e3;
    let conductivite = positif(&e, "conductivite");
    // Ce qu'il faut d'énergie pour chauffer un mètre cube d'un degré.
    let chaleur = positif(&e, "densite") * positif(&e, "capacite");
    let echange = e["echange"].nombre().unwrap_or(0.0).max(0.0);
    let ambiante = e["ambiante"].nombre().unwrap_or(20.0);

    let maille = largeur.max(hauteur) / MAILLES;
    let colonnes = ((largeur / maille).round() as usize).max(1);
    let lignes = ((hauteur / maille).round() as usize).max(1);
    let diffusion = conductivite / chaleur / (maille * maille);
    let refroidit = 2.0 * echange / (chaleur * epaisseur);
    // Au-delà de 1 / (4 × diffusion + refroidit), le calcul diverge.
    let dt = 0.8 / (4.0 * diffusion + refroidit);

    let mut apport = vec![0.0; colonnes * lignes];
    for s in e["sources"].liste() {
        let puissance = s["puissance"].nombre().unwrap_or(0.0);
        let demi = s["cote"].nombre().unwrap_or(1.0).max(0.0) / 2e3;
        let (x, y) = (
            s["x"].nombre().unwrap_or(0.0) / 1e3,
            s["y"].nombre().unwrap_or(0.0) / 1e3,
        );
        // Les mailles dont le centre est sous la source ; une au moins.
        let sous = |centre: f64, n: usize| {
            let debut = ((centre - demi) / maille - 0.5).ceil().max(0.0) as usize;
            let fin = ((centre + demi) / maille + 0.5).floor().max(0.0) as usize;
            let milieu = ((centre / maille).max(0.0) as usize).min(n - 1);
            match (debut.min(n), fin.min(n)) {
                (d, f) if d < f => d..f,
                _ => milieu..milieu + 1,
            }
        };
        let (cx, cy) = (sous(x, colonnes), sous(y, lignes));
        let volume = (cx.len() * cy.len()) as f64 * maille * maille * epaisseur;
        let kelvins = puissance / volume / chaleur * dt;
        for l in cy {
            for c in cx.clone() {
                apport[l * colonnes + c] += kelvins;
            }
        }
    }

    PLAQUE.with_borrow_mut(|p| {
        let avant = p
            .take()
            .filter(|p| !e["neuve"].vrai() && (p.colonnes, p.lignes) == (colonnes, lignes));
        let (temperatures, temps) = avant.map_or_else(
            || (vec![ambiante; colonnes * lignes], 0.0),
            |p| (p.temperatures, p.temps),
        );
        *p = Some(Plaque {
            colonnes,
            lignes,
            maille,
            dt,
            ambiante,
            conduction: diffusion * dt,
            perte: refroidit * dt,
            apport,
            suivantes: temperatures.clone(),
            temperatures,
            temps,
            vitesse: f64::INFINITY,
        });
    });
    objet! { "colonnes" => colonnes, "lignes" => lignes }
}

impl Plaque {
    /// Un pas de temps. Les bords ne laissent pas passer la chaleur : une
    /// voisine absente vaut la maille elle-même.
    fn pas(&mut self) {
        let (n, m) = (self.colonnes, self.lignes);
        let mut plus = 0.0f64;
        for l in 0..m {
            let ici = &self.temperatures[l * n..(l + 1) * n];
            let haut = &self.temperatures[l.saturating_sub(1) * n..][..n];
            let bas = &self.temperatures[(l + 1).min(m - 1) * n..][..n];
            let apport = &self.apport[l * n..(l + 1) * n];
            let sortie = &mut self.suivantes[l * n..(l + 1) * n];
            for c in 0..n {
                let t = ici[c];
                let voisines =
                    haut[c] + bas[c] + ici[c.saturating_sub(1)] + ici[(c + 1).min(n - 1)];
                let change = self.conduction * (voisines - 4.0 * t)
                    - self.perte * (t - self.ambiante)
                    + apport[c];
                sortie[c] = t + change;
                plus = plus.max(change.abs());
            }
        }
        std::mem::swap(&mut self.temperatures, &mut self.suivantes);
        self.temps += self.dt;
        self.vitesse = plus / self.dt;
    }
}

/// Avance de `secondes` ; rend les températures, ligne par ligne.
fn avancer(e: Json) -> Vec<f32> {
    PLAQUE.with_borrow_mut(|p| {
        let p = p.as_mut().expect("la plaque n'est pas préparée");
        let secondes = e["secondes"].nombre().unwrap_or(0.0).max(0.0);
        // Un nombre de pas borné : la page ne se fige pas.
        let pas = ((secondes / p.dt).round() as usize).min(20_000);
        for _ in 0..pas {
            p.pas();
        }
        p.temperatures.iter().map(|t| *t as f32).collect()
    })
}

/// Où en est la plaque : le temps, le point le plus chaud (en millimètres), la
/// moyenne, et si plus rien ne bouge.
fn mesurer(_: Json) -> Json {
    PLAQUE.with_borrow(|p| {
        let p = p.as_ref().expect("la plaque n'est pas préparée");
        let (rang, max) = p
            .temperatures
            .iter()
            .enumerate()
            .fold(
                (0, f64::MIN),
                |m, (i, t)| if *t > m.1 { (i, *t) } else { m },
            );
        let milieu = |rang: usize| (rang as f64 + 0.5) * p.maille * 1e3;
        objet! {
            "temps" => p.temps,
            "max" => max,
            "x" => milieu(rang % p.colonnes),
            "y" => milieu(rang / p.colonnes),
            "moyenne" => p.temperatures.iter().sum::<f64>() / p.temperatures.len() as f64,
            "stable" => p.vitesse < 1e-3,
        }
    })
}

binome::exporter!(preparer, avancer, mesurer);
