//! Le calcul de la carte. Chaque fonction de `exporter!` s'appelle depuis
//! carte.js : elle reçoit un objet JSON, et rend du JSON ou un tableau de
//! nombres (Vec<f64>, Vec<f32>, Vec<u8>).

use binome::{Json, objet};

/// Combien de nombres premiers jusqu'à `limite`, et le dernier.
fn premiers(entree: Json) -> Json {
    let limite = entree["limite"].nombre().unwrap_or(0.0) as usize;
    // Le crible d'Ératosthène : on raye les multiples de chaque premier.
    let mut raye = vec![false; limite + 1];
    let (mut combien, mut dernier) = (0, 0);
    for n in 2..=limite {
        if raye[n] {
            continue;
        }
        combien += 1;
        dernier = n;
        // Dans une page, usize n'a que 32 bits : on divise, n * n déborderait.
        if n <= limite / n {
            for multiple in (n * n..=limite).step_by(n) {
                raye[multiple] = true;
            }
        }
    }
    objet! { "combien" => combien, "dernier" => dernier }
}

binome::exporter!(premiers);
