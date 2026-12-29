//! Le chiffrement d'une notification (`docs/sonner.md` § 3) : le service de
//! Google, d'Apple ou de Mozilla la porte sans pouvoir la lire (RFC 8291,
//! RFC 8188), et sait qu'elle vient de ce Binome (RFC 8292).

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use ring::rand::{SecureRandom, SystemRandom};
use ring::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, KeyPair};
use ring::{aead, agreement, hkdf};

/// Un point de P-256, non compressé.
const POINT: usize = 65;
/// Le secret que le navigateur partage avec Binome.
const SECRET: usize = 16;
/// Le texte est complété jusqu'à un multiple de ceci : sa longueur ne dit rien.
const BLOC: usize = 512;
/// Le plus long texte : les services refusent un corps de plus de 4096 octets.
pub(super) const MAX_CLAIR: usize = 7 * BLOC - 1;
/// Le jeton de Binome vaut douze heures ; un jour au plus est permis.
const VIE_JETON: i64 = 12 * 3600;
/// Qui envoie : les services veulent une adresse, la même pour tous les Binome.
const EXPEDITEUR: &str = "https://github.com/fnyaker/binome";

/// Les clés publiques d'un navigateur abonné.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Destinataire {
    point: [u8; POINT],
    secret: [u8; SECRET],
}

fn octets<const N: usize>(texte: &str) -> Option<[u8; N]> {
    B64.decode(texte.trim_end_matches('='))
        .ok()?
        .try_into()
        .ok()
}

impl Destinataire {
    /// Les clés telles que le navigateur les donne (base64url).
    pub(super) fn lire(p256dh: &str, auth: &str) -> Option<Self> {
        let point: [u8; POINT] = octets(p256dh)?;
        let secret = octets(auth)?;
        (point[0] == 4).then_some(Self { point, secret })
    }
}

struct Longueur(usize);

impl hkdf::KeyType for Longueur {
    fn len(&self) -> usize {
        self.0
    }
}

fn etirer<const N: usize>(prk: &hkdf::Prk, infos: &[&[u8]]) -> [u8; N] {
    let mut sortie = [0; N];
    prk.expand(infos, Longueur(N))
        .and_then(|o| o.fill(&mut sortie))
        .expect("une longueur permise");
    sortie
}

/// La clé et le nonce d'un message, d'après le secret convenu avec le navigateur.
fn cles(convenu: &[u8], a: &Destinataire, de: &[u8], sel: &[u8]) -> ([u8; 16], [u8; 12]) {
    let prk = hkdf::Salt::new(hkdf::HKDF_SHA256, &a.secret).extract(convenu);
    let ikm: [u8; 32] = etirer(&prk, &[b"WebPush: info\0", &a.point, de]);
    let prk = hkdf::Salt::new(hkdf::HKDF_SHA256, sel).extract(&ikm);
    (
        etirer(&prk, &[b"Content-Encoding: aes128gcm\0"]),
        etirer(&prk, &[b"Content-Encoding: nonce\0"]),
    )
}

/// Le corps `aes128gcm` : l'en-tête, puis `clair` chiffré.
fn sceller(
    convenu: &[u8],
    a: &Destinataire,
    de: &[u8],
    sel: [u8; 16],
    mut clair: Vec<u8>,
) -> Vec<u8> {
    let (cle, nonce) = cles(convenu, a, de, &sel);
    let cle = aead::UnboundKey::new(&aead::AES_128_GCM, &cle).expect("16 octets");
    aead::LessSafeKey::new(cle)
        .seal_in_place_append_tag(
            aead::Nonce::assume_unique_for_key(nonce),
            aead::Aad::empty(),
            &mut clair,
        )
        .expect("un message court");
    let mut corps = Vec::from(sel);
    corps.extend(4096_u32.to_be_bytes());
    corps.push(POINT as u8);
    corps.extend(de);
    corps.extend(clair);
    corps
}

/// Marque la fin du texte, puis le complète.
fn completer(mut clair: Vec<u8>) -> Vec<u8> {
    clair.push(2);
    let long = clair.len().next_multiple_of(BLOC);
    clair.resize(long, 0);
    clair
}

/// Chiffre `clair` pour ce navigateur seul ; `None` : ses clés ne valent rien,
/// ou le texte est trop long.
pub(super) fn chiffrer(a: &Destinataire, clair: &[u8]) -> Option<Vec<u8>> {
    if clair.len() > MAX_CLAIR {
        return None;
    }
    let hasard = SystemRandom::new();
    let mut sel = [0; 16];
    hasard.fill(&mut sel).ok()?;
    let ephemere = agreement::EphemeralPrivateKey::generate(&agreement::ECDH_P256, &hasard).ok()?;
    let public = ephemere.compute_public_key().ok()?;
    let sien = agreement::UnparsedPublicKey::new(&agreement::ECDH_P256, a.point);
    agreement::agree_ephemeral(ephemere, &sien, |convenu| {
        sceller(convenu, a, public.as_ref(), sel, completer(clair.into()))
    })
    .ok()
}

/// La clé qui dit aux services que l'envoi vient de ce Binome.
pub(super) struct Identite {
    paire: EcdsaKeyPair,
    /// PKCS#8, en base64url : ce qui se garde.
    pub(super) secrete: String,
}

impl Identite {
    pub(super) fn nouvelle() -> Self {
        let pkcs8 =
            EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &SystemRandom::new())
                .expect("du hasard");
        Self::lire(&B64.encode(pkcs8)).expect("une clé neuve")
    }

    pub(super) fn lire(secrete: &str) -> Option<Self> {
        let pkcs8 = B64.decode(secrete).ok()?;
        let paire = EcdsaKeyPair::from_pkcs8(
            &ECDSA_P256_SHA256_FIXED_SIGNING,
            &pkcs8,
            &SystemRandom::new(),
        )
        .ok()?;
        Some(Self {
            paire,
            secrete: secrete.into(),
        })
    }

    /// Celle que le navigateur demande pour s'abonner.
    pub(super) fn publique(&self) -> String {
        B64.encode(self.paire.public_key())
    }

    /// L'en-tête `Authorization` d'un envoi au service `origine`.
    pub(super) fn autorisation(&self, origine: &str, maintenant: i64) -> String {
        let demande = serde_json::json!({
            "aud": origine, "exp": maintenant + VIE_JETON, "sub": EXPEDITEUR,
        });
        let signe = format!(
            "{}.{}",
            B64.encode(r#"{"typ":"JWT","alg":"ES256"}"#),
            B64.encode(demande.to_string())
        );
        let signature = self
            .paire
            .sign(&SystemRandom::new(), signe.as_bytes())
            .expect("du hasard");
        format!(
            "vapid t={signe}.{}, k={}",
            B64.encode(signature),
            self.publique()
        )
    }
}

/// Un faux navigateur, pour les tests : il s'abonne et déchiffre.
#[cfg(test)]
pub(super) mod essai {
    use super::*;

    pub(crate) struct Navigateur {
        privee: agreement::EphemeralPrivateKey,
        pub(crate) p256dh: String,
        pub(crate) auth: String,
    }

    impl Navigateur {
        pub(crate) fn nouveau() -> Self {
            let privee = agreement::EphemeralPrivateKey::generate(
                &agreement::ECDH_P256,
                &SystemRandom::new(),
            )
            .unwrap();
            Self {
                p256dh: B64.encode(privee.compute_public_key().unwrap()),
                auth: B64.encode([7; SECRET]),
                privee,
            }
        }

        pub(crate) fn ouvrir(self, corps: &[u8]) -> Vec<u8> {
            let moi = Destinataire::lire(&self.p256dh, &self.auth).unwrap();
            let (sel, reste) = corps.split_at(16);
            assert_eq!(reste[..5], [0, 0, 16, 0, POINT as u8]);
            let (de, chiffre) = reste[5..].split_at(POINT);
            let autre = agreement::UnparsedPublicKey::new(&agreement::ECDH_P256, de);
            let (cle, nonce) =
                agreement::agree_ephemeral(self.privee, &autre, |c| cles(c, &moi, de, sel))
                    .unwrap();
            let cle = aead::UnboundKey::new(&aead::AES_128_GCM, &cle).unwrap();
            let mut clair = chiffre.to_vec();
            aead::LessSafeKey::new(cle)
                .open_in_place(
                    aead::Nonce::assume_unique_for_key(nonce),
                    aead::Aad::empty(),
                    &mut clair,
                )
                .unwrap();
            clair.truncate(clair.len() - 16);
            clair
        }
    }
}

#[cfg(test)]
mod tests {
    use super::essai::Navigateur;
    use super::*;

    /// L'exemple complet de la RFC 8291, annexe A.
    #[test]
    fn the_rfc_example_comes_out_byte_for_byte() {
        let lire = |t: &str| B64.decode(t).unwrap();
        let a = Destinataire::lire(
            "BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4",
            "BTBZMqHH6r4Tts7J_aSIgg",
        )
        .unwrap();
        let de = lire(
            "BP4z9KsN6nGRTbVYI_c7VJSPQTBtkgcy27mlmlMoZIIgDll6e3vCYLocInmYWAmS6TlzAC8wEqKK6PBru3jl7A8",
        );
        let mut clair = b"When I grow up, I want to be a watermelon".to_vec();
        clair.push(2);
        let corps = sceller(
            &lire("kyrL1jIIOHEzg3sM2ZWRHDRB62YACZhhSlknJ672kSs"),
            &a,
            &de,
            lire("DGv6ra1nlYgDCS1FRnbzlw").try_into().unwrap(),
            clair,
        );
        assert_eq!(
            B64.encode(corps),
            "DGv6ra1nlYgDCS1FRnbzlwAAEABBBP4z9KsN6nGRTbVYI_c7VJSPQTBtkgcy27mlmlMoZIIgDll6e3vCYLocInmYWAmS6TlzAC8wEqKK6PBru3jl7A_yl95bQpu6cVPTpK4Mqgkf1CXztLVBSt2Ks3oZwbuwXPXLWyouBWLVWGNWQexSgSxsj_Qulcy4a-fN"
        );
    }

    #[test]
    fn only_the_browser_reads_it_and_its_length_says_nothing() {
        let mut tailles = Vec::new();
        for texte in ["", "court", &"x".repeat(511)] {
            let n = Navigateur::nouveau();
            let a = Destinataire::lire(&n.p256dh, &n.auth).unwrap();
            let corps = chiffrer(&a, texte.as_bytes()).unwrap();
            assert_ne!(chiffrer(&a, texte.as_bytes()).unwrap(), corps);
            tailles.push(corps.len());
            let clair = n.ouvrir(&corps);
            let fin = clair.iter().rposition(|o| *o != 0).unwrap();
            assert_eq!((&clair[..fin], clair[fin]), (texte.as_bytes(), 2));
        }
        assert_eq!(tailles[0], tailles[1]);
        assert_eq!(tailles[0], tailles[2], "511 octets et leur marque");
    }

    #[test]
    fn a_body_never_exceeds_what_the_services_take() {
        let n = Navigateur::nouveau();
        let a = Destinataire::lire(&n.p256dh, &n.auth).unwrap();
        let long = chiffrer(&a, &[b'x'; MAX_CLAIR]).unwrap().len();
        assert!((3500..=4096).contains(&long), "{long}");
        assert_eq!(chiffrer(&a, &[b'x'; MAX_CLAIR + 1]), None);
    }

    #[test]
    fn unreadable_keys_are_refused() {
        let n = Navigateur::nouveau();
        assert!(Destinataire::lire(&format!("{}=", n.p256dh), &format!("{}==", n.auth)).is_some());
        assert_eq!(Destinataire::lire("", &n.auth), None);
        assert_eq!(Destinataire::lire(&n.p256dh, "AAAA"), None);
        assert_eq!(Destinataire::lire(&n.p256dh, "é"), None);
        let compresse = B64.encode([2; POINT]);
        assert_eq!(Destinataire::lire(&compresse, &n.auth), None);
        // La bonne forme, mais pas un point de la courbe.
        let hors = Destinataire::lire(&B64.encode([4; POINT]), &n.auth).unwrap();
        assert_eq!(chiffrer(&hors, b"x"), None);
    }

    #[test]
    fn the_service_can_check_who_sends_and_until_when() {
        use ring::signature::{ECDSA_P256_SHA256_FIXED, UnparsedPublicKey};
        let i = Identite::nouvelle();
        let relue = Identite::lire(&i.secrete).unwrap();
        assert_eq!(relue.publique(), i.publique());
        assert!(Identite::lire("AAAA").is_none() && Identite::lire("é").is_none());
        let entete = relue.autorisation("https://fcm.googleapis.com", 1000);
        let (jeton, cle) = entete
            .strip_prefix("vapid t=")
            .unwrap()
            .split_once(", k=")
            .unwrap();
        assert_eq!(cle, i.publique());
        let (signe, signature) = jeton.rsplit_once('.').unwrap();
        UnparsedPublicKey::new(&ECDSA_P256_SHA256_FIXED, B64.decode(cle).unwrap())
            .verify(signe.as_bytes(), &B64.decode(signature).unwrap())
            .unwrap();
        let (tete, demande) = signe.split_once('.').unwrap();
        let json =
            |t| serde_json::from_slice::<serde_json::Value>(&B64.decode(t).unwrap()).unwrap();
        assert_eq!(
            json(tete),
            serde_json::json!({ "typ": "JWT", "alg": "ES256" })
        );
        assert_eq!(
            json(demande),
            serde_json::json!({ "aud": "https://fcm.googleapis.com", "exp": 44200, "sub": EXPEDITEUR })
        );
    }
}
