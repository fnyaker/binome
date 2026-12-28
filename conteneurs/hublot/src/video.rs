//! Les images encodées : H.264 par x264, bandes JPEG, captures PNG.

use std::ffi::{c_float, c_int};
use std::ptr::NonNull;

use binome_hublot::messages::reduite;
use yuv::{
    BufferStoreMut, YuvConversionMode, YuvPlanarImageMut, YuvRange, YuvStandardMatrix,
    bgra_to_yuv420,
};

/// Une image du bureau : des points B, G, R, puis un octet sans usage.
#[derive(Clone, Copy)]
pub struct Points<'a> {
    pub octets: &'a [u8],
    pub largeur: u16,
    pub hauteur: u16,
}

impl Points<'_> {
    fn pas(self) -> usize {
        usize::from(self.largeur) * 4
    }

    /// Les lignes de `haut`, sur `hauteur`.
    pub fn bande(self, haut: u16, hauteur: u16) -> Self {
        let debut = usize::from(haut) * self.pas();
        Self {
            octets: &self.octets[debut..debut + usize::from(hauteur) * self.pas()],
            hauteur,
            ..self
        }
    }
}

#[repr(C)]
struct Pont {
    _prive: [u8; 0],
}

unsafe extern "C" {
    fn hublot_x264_ouvrir(
        largeur: c_int,
        hauteur: c_int,
        images: c_int,
        debit: c_int,
        nettete: c_float,
        fils: c_int,
    ) -> *mut Pont;
    fn hublot_x264_regler(h: *mut Pont, images: c_int, debit: c_int, nettete: c_float) -> c_int;
    fn hublot_x264_encoder(
        h: *mut Pont,
        plans: *const [*mut u8; 3],
        pas: *const [c_int; 3],
        rang: i64,
        cle: c_int,
        octets: *mut *const u8,
    ) -> c_int;
    fn hublot_x264_fermer(h: *mut Pont);
}

/// Un encodeur H.264, pour une taille d'écran.
pub struct H264 {
    pont: NonNull<Pont>,
    plans: YuvPlanarImageMut<'static, u8>,
    largeur: u16,
    hauteur: u16,
    reglage: Reglage,
    rang: i64,
}

/// Ce que l'encodeur doit tenir.
#[derive(Clone, Copy, PartialEq)]
pub struct Reglage {
    /// Images par seconde.
    pub images: u32,
    /// Plafond en kbit/s ; 0 : aucun.
    pub debit: u32,
    pub nettete: u32,
}

impl H264 {
    fn ouvrir(points: Points, reglage: Reglage) -> Result<Self, String> {
        // Au-delà de quatre, x264 coupe l'image trop fin pour y gagner.
        let fils = std::thread::available_parallelism().map_or(1, |n| n.get().min(4));
        // SAFETY : que des nombres ; le pont rend nul s'il échoue.
        let pont = unsafe {
            hublot_x264_ouvrir(
                points.largeur.into(),
                points.hauteur.into(),
                reglage.images as c_int,
                reglage.debit as c_int,
                reglage.nettete as c_float,
                fils as c_int,
            )
        };
        Ok(Self {
            pont: NonNull::new(pont).ok_or("x264 ne s'ouvre pas")?,
            plans: YuvPlanarImageMut::alloc(
                points.largeur.into(),
                points.hauteur.into(),
                yuv::YuvChromaSubsampling::Yuv420,
            ),
            largeur: points.largeur,
            hauteur: points.hauteur,
            reglage,
            rang: 0,
        })
    }

    /// Règle `encodeur`, ou l'ouvre s'il ne convient plus. Rend vrai s'il est
    /// neuf : l'image suivante sera une image clé.
    pub fn preparer(
        encodeur: &mut Option<Self>,
        points: Points,
        reglage: Reglage,
    ) -> Result<bool, String> {
        if let Some(e) = encodeur
            && (e.largeur, e.hauteur) == (points.largeur, points.hauteur)
            && (e.reglage.debit == 0) == (reglage.debit == 0)
        {
            if e.reglage != reglage {
                // SAFETY : `pont` vient de `hublot_x264_ouvrir`, encore ouvert.
                let etat = unsafe {
                    hublot_x264_regler(
                        e.pont.as_ptr(),
                        reglage.images as c_int,
                        reglage.debit as c_int,
                        reglage.nettete as c_float,
                    )
                };
                if etat < 0 {
                    return Err("x264 refuse ce réglage".into());
                }
                e.reglage = reglage;
            }
            return Ok(false);
        }
        // L'ancien se ferme d'abord : deux à la fois doubleraient la mémoire.
        *encodeur = None;
        *encodeur = Some(Self::ouvrir(points, reglage)?);
        Ok(true)
    }

    pub fn encoder(&mut self, points: Points, cle: bool) -> Result<Vec<u8>, String> {
        bgra_to_yuv420(
            &mut self.plans,
            points.octets,
            points.pas() as u32,
            YuvRange::Limited,
            YuvStandardMatrix::Bt709,
            YuvConversionMode::Balanced,
        )
        .map_err(|e| format!("conversion des couleurs : {e}"))?;
        self.rang += 1;
        let pas = [
            self.plans.y_stride as c_int,
            self.plans.u_stride as c_int,
            self.plans.v_stride as c_int,
        ];
        let plan = |p: &mut BufferStoreMut<'_, u8>| p.borrow_mut().as_mut_ptr();
        let plans = [
            plan(&mut self.plans.y_plane),
            plan(&mut self.plans.u_plane),
            plan(&mut self.plans.v_plane),
        ];
        let mut octets = std::ptr::null();
        // SAFETY : les trois plans ont la taille donnée à l'ouverture, et x264 ne
        // les lit que pendant l'appel.
        let taille = unsafe {
            hublot_x264_encoder(
                self.pont.as_ptr(),
                &plans,
                &pas,
                self.rang,
                cle.into(),
                &mut octets,
            )
        };
        match usize::try_from(taille) {
            Ok(taille) if taille > 0 => {
                // SAFETY : x264 garde ces octets jusqu'à l'appel suivant ; ils sont
                // copiés tout de suite.
                Ok(unsafe { std::slice::from_raw_parts(octets, taille) }.to_vec())
            }
            _ => Err("x264 n'a pas rendu d'image".into()),
        }
    }
}

impl Drop for H264 {
    fn drop(&mut self) {
        // SAFETY : ouvert par `hublot_x264_ouvrir`, fermé une seule fois.
        unsafe { hublot_x264_fermer(self.pont.as_ptr()) }
    }
}

/// Une bande en JPEG, à la qualité la plus proche de cette netteté.
pub fn jpeg(points: Points, nettete: u32) -> Result<Vec<u8>, String> {
    // 10 donne 95, 25 donne 70, 45 donne 37.
    let qualite = 95 - nettete.saturating_sub(10) * 5 / 3;
    let mut octets = Vec::new();
    jpeg_encoder::Encoder::new(&mut octets, qualite.clamp(1, 100) as u8)
        .encode(
            points.octets,
            points.largeur,
            points.hauteur,
            jpeg_encoder::ColorType::Bgra,
        )
        .map_err(|e| format!("JPEG : {e}"))?;
    Ok(octets)
}

/// Une partie de l'image en PNG : `x`, `y`, largeur et hauteur, dans l'image.
/// Réduite, si `cote` le demande, à la moyenne des points qu'elle couvre.
pub fn png(
    points: Points,
    [x, y, largeur, hauteur]: [u32; 4],
    cote: Option<u32>,
) -> Result<Vec<u8>, String> {
    let mut rgb: Vec<u8> = Vec::with_capacity((largeur * hauteur * 3) as usize);
    for ligne in points
        .octets
        .chunks_exact(points.pas())
        .skip(y as usize)
        .take(hauteur as usize)
    {
        for p in ligne[x as usize * 4..][..largeur as usize * 4]
            .as_chunks::<4>()
            .0
        {
            rgb.extend([p[2], p[1], p[0]]);
        }
    }
    let (l, h) = reduite(largeur, hauteur, cote);
    if (l, h) != (largeur, hauteur) {
        rgb = reduire(
            &rgb,
            (largeur as usize, hauteur as usize),
            (l as usize, h as usize),
        );
    }
    let (largeur, hauteur) = (l, h);
    let mut octets = Vec::new();
    let mut encodeur = png::Encoder::new(&mut octets, largeur, hauteur);
    encodeur.set_color(png::ColorType::Rgb);
    encodeur.set_compression(png::Compression::Fast);
    encodeur
        .write_header()
        .and_then(|mut e| e.write_image_data(&rgb))
        .map_err(|e| format!("PNG : {e}"))?;
    Ok(octets)
}

/// Chaque point est la moyenne de ceux qu'il remplace.
fn reduire(rgb: &[u8], (l, h): (usize, usize), (l2, h2): (usize, usize)) -> Vec<u8> {
    let bornes = |i: usize, n: usize, n2: usize| i * n / n2..((i + 1) * n).div_ceil(n2);
    let mut petit = Vec::with_capacity(l2 * h2 * 3);
    for y in 0..h2 {
        for x in 0..l2 {
            let (mut somme, mut combien) = ([0u32; 3], 0);
            for ligne in bornes(y, h, h2) {
                for colonne in bornes(x, l, l2) {
                    let p = &rgb[(ligne * l + colonne) * 3..][..3];
                    for (s, c) in somme.iter_mut().zip(p) {
                        *s += u32::from(*c);
                    }
                    combien += 1;
                }
            }
            petit.extend(somme.map(|s| (s / combien) as u8));
        }
    }
    petit
}
