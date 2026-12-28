//! Retoucher une image par calcul (docs/images.md § 2) : rien n'est inventé, le
//! même geste donne la même image. Ni fichier, ni réseau : des octets, une pile
//! d'opérations, des octets. Et de quoi confier une zone à un modèle sans
//! toucher au reste (§ 4).

mod calculs;
mod fichier;
mod fond;
mod pile;
mod zone;

pub use fichier::{Format, Lue, MAX_OCTETS, MAX_PIXELS, ecrire, lire, reduire};
pub use image::RgbaImage;
pub use pile::{MAX_OPERATIONS, Operation, Sens, appliquer, lire_pile, lire_zone};
pub use zone::{COTE_MODELE, Cadre, Zone};
