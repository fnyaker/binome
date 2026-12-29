//! Granite Embedding 97M multilingue R2 (IBM, Apache-2.0), exécuté sur le
//! processeur : un ModernBERT de 12 couches dont le premier jeton donne le
//! sens du texte. Écrit ici plutôt que pris à `candle-transformers`, dont le
//! ModernBERT n'a pas l'activation SiLU de ce modèle.

use std::path::Path;

use binome_langue::tr;
use candle_core::{D, DType, Device, IndexOp, Result, Tensor};
use candle_nn::{Embedding, LayerNorm, Linear, Module, VarBuilder, ops};
use tokenizers::Tokenizer;

use crate::sens::{DIMENSIONS, Sens, Vecteur};

const COUCHES: usize = 12;
const TETES: usize = 12;
const VOCABULAIRE: usize = 180_000;
const INTERMEDIAIRE: usize = 1536;
/// Une couche sur trois voit tout le texte, les autres 64 jetons de chaque côté.
const GLOBALE: usize = 3;
const FENETRE: usize = 64;
const THETA_GLOBAL: f64 = 150_000.0;
const THETA_LOCAL: f64 = 160_000.0;
const EPSILON: f64 = 1e-5;
/// Un passage plus long est coupé : 2 000 caractères en font bien moins.
const MAX_JETONS: usize = 1024;

/// Les fichiers du modèle, dans son dossier.
pub const POIDS: &str = "model.safetensors";
pub const JETONS: &str = "tokenizer.json";

struct Couche {
    norme_attention: Option<LayerNorm>,
    qkv: Linear,
    sortie: Linear,
    norme_reseau: LayerNorm,
    entree: Linear,
    retour: Linear,
}

/// Les angles des positions (RoPE) : cosinus et sinus.
type Angles = (Tensor, Tensor);

/// Le modèle, chargé.
pub struct Granite {
    jetons: Tokenizer,
    mots: Embedding,
    norme: LayerNorm,
    couches: Vec<Couche>,
    norme_finale: LayerNorm,
}

fn norme(vb: VarBuilder) -> Result<LayerNorm> {
    Ok(LayerNorm::new_no_bias(
        vb.get(DIMENSIONS, "weight")?,
        EPSILON,
    ))
}

fn couche(vb: &VarBuilder, i: usize) -> Result<Couche> {
    let vb = vb.pp(format!("layers.{i}"));
    let lineaire = |entree, sortie, nom| candle_nn::linear_no_bias(entree, sortie, vb.pp(nom));
    Ok(Couche {
        // La première couche n'en a pas : l'entrée est déjà normée.
        norme_attention: (i > 0).then(|| norme(vb.pp("attn_norm"))).transpose()?,
        qkv: lineaire(DIMENSIONS, 3 * DIMENSIONS, "attn.Wqkv")?,
        sortie: lineaire(DIMENSIONS, DIMENSIONS, "attn.Wo")?,
        norme_reseau: norme(vb.pp("mlp_norm"))?,
        entree: lineaire(DIMENSIONS, 2 * INTERMEDIAIRE, "mlp.Wi")?,
        retour: lineaire(INTERMEDIAIRE, DIMENSIONS, "mlp.Wo")?,
    })
}

fn angles(n: usize, theta: f64) -> Result<Angles> {
    let moitie = DIMENSIONS / TETES / 2;
    let pas = |i: usize| theta.powf(-(i as f64) / moitie as f64);
    let tous: Vec<f32> = (0..n)
        .flat_map(|p| (0..moitie).map(move |i| (p as f64 * pas(i)) as f32))
        .collect();
    let a = Tensor::from_vec(tous, (n, moitie), &Device::Cpu)?;
    let a = Tensor::cat(&[&a, &a], 1)?;
    Ok((a.cos()?, a.sin()?))
}

/// Tourne les vecteurs (têtes, jetons, taille) selon leur position.
fn tourner(x: &Tensor, (cos, sin): &Angles) -> Result<Tensor> {
    let moitie = x.dim(D::Minus1)? / 2;
    let (a, b) = (
        x.narrow(D::Minus1, 0, moitie)?,
        x.narrow(D::Minus1, moitie, moitie)?,
    );
    let tourne = Tensor::cat(&[&b.neg()?, &a], D::Minus1)?;
    x.broadcast_mul(cos)? + tourne.broadcast_mul(sin)?
}

/// Ce qu'une couche locale ne voit pas : moins l'infini hors de la fenêtre.
fn fenetre(n: usize) -> Result<Tensor> {
    let m: Vec<f32> = (0..n * n)
        .map(|i| match (i / n).abs_diff(i % n) <= FENETRE {
            true => 0.0,
            false => f32::NEG_INFINITY,
        })
        .collect();
    Tensor::from_vec(m, (n, n), &Device::Cpu)
}

impl Couche {
    fn passer(&self, x: &Tensor, angles: &Angles, masque: Option<&Tensor>) -> Result<Tensor> {
        let entree = match &self.norme_attention {
            Some(n) => n.forward(x)?,
            None => x.clone(),
        };
        let x = (x + self.attention(&entree, angles, masque)?)?;
        let deux = self.entree.forward(&self.norme_reseau.forward(&x)?)?;
        let deux = deux.chunk(2, D::Minus1)?;
        let reseau = self.retour.forward(&(deux[0].silu()? * &deux[1])?)?;
        x + reseau
    }

    fn attention(&self, x: &Tensor, angles: &Angles, masque: Option<&Tensor>) -> Result<Tensor> {
        let (n, taille) = x.dims2()?;
        let par_tete = taille / TETES;
        // (3, têtes, jetons, taille)
        let qkv = self.qkv.forward(x)?.reshape((n, 3, TETES, par_tete))?;
        let qkv = qkv.permute((1, 2, 0, 3))?.contiguous()?;
        let q = tourner(&qkv.i(0)?, angles)?.contiguous()?;
        let k = tourner(&qkv.i(1)?, angles)?.contiguous()?;
        let v = qkv.i(2)?.contiguous()?;
        let k = k.transpose(1, 2)?.contiguous()?;
        let mut poids = (q.matmul(&k)? * (par_tete as f64).powf(-0.5))?;
        if let Some(m) = masque {
            poids = poids.broadcast_add(m)?;
        }
        let x = ops::softmax_last_dim(&poids)?.matmul(&v)?;
        let x = x.transpose(0, 1)?.contiguous()?.reshape((n, taille))?;
        self.sortie.forward(&x)
    }
}

impl Granite {
    /// Charge le modèle de ce dossier.
    pub fn charger(dossier: &Path) -> std::result::Result<Granite, String> {
        let rate = |e: &dyn std::fmt::Display| tr!("Modèle de sens illisible : {e}");
        let jetons = Tokenizer::from_file(dossier.join(JETONS)).map_err(|e| rate(&e))?;
        let octets = std::fs::read(dossier.join(POIDS)).map_err(|e| rate(&e))?;
        Granite::assembler(jetons, octets).map_err(|e| rate(&e))
    }

    fn assembler(jetons: Tokenizer, octets: Vec<u8>) -> Result<Granite> {
        let vb = VarBuilder::from_buffered_safetensors(octets, DType::F32, &Device::Cpu)?;
        let mots =
            candle_nn::embedding(VOCABULAIRE, DIMENSIONS, vb.pp("embeddings.tok_embeddings"))?;
        Ok(Granite {
            jetons,
            mots,
            norme: norme(vb.pp("embeddings.norm"))?,
            couches: (0..COUCHES)
                .map(|i| couche(&vb, i))
                .collect::<Result<_>>()?,
            norme_finale: norme(vb.pp("final_norm"))?,
        })
    }

    fn passer(&self, ids: &[u32]) -> Result<Vec<f32>> {
        let n = ids.len();
        let (globaux, locaux) = (angles(n, THETA_GLOBAL)?, angles(n, THETA_LOCAL)?);
        let masque = (n > FENETRE + 1).then(|| fenetre(n)).transpose()?;
        let ids = Tensor::new(ids, &Device::Cpu)?;
        let mut x = self.norme.forward(&self.mots.forward(&ids)?)?;
        for (i, c) in self.couches.iter().enumerate() {
            x = match i % GLOBALE {
                0 => c.passer(&x, &globaux, None)?,
                _ => c.passer(&x, &locaux, masque.as_ref())?,
            };
        }
        self.norme_finale.forward(&x.i(0..1)?)?.i(0)?.to_vec1()
    }
}

impl Sens for Granite {
    fn vecteur(&self, texte: &str) -> std::result::Result<Vecteur, String> {
        let jetons = self.jetons.encode(texte, true).map_err(|e| e.to_string())?;
        let ids = jetons.get_ids();
        let v = self
            .passer(&ids[..ids.len().min(MAX_JETONS)])
            .map_err(|e| e.to_string())?;
        Vecteur::de(&v).ok_or_else(|| tr!("Le modèle a rendu un sens vide.").into())
    }
}
