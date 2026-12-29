use axum::body::to_bytes;

use super::*;

#[test]
fn a_range_is_one_piece_within_the_file() {
    let p = |t: &str, taille| plage(Some(t), taille);
    assert_eq!(plage(None, 10), Plage::Tout);
    assert_eq!(p("bytes=0-3", 10), Plage::Partie(0, 3));
    assert_eq!(p("bytes= 2 - 2 ", 10), Plage::Partie(2, 2));
    assert_eq!(p("bytes=4-", 10), Plage::Partie(4, 9));
    assert_eq!(p("bytes=9-", 10), Plage::Partie(9, 9));
    assert_eq!(p("bytes=3-99", 10), Plage::Partie(3, 9), "coupée à la fin");
    assert_eq!(p("bytes=3-9", 10), Plage::Partie(3, 9));
    assert_eq!(p("bytes=-4", 10), Plage::Partie(6, 9), "les derniers");
    assert_eq!(p("bytes=-99", 10), Plage::Partie(0, 9));
    for hors in ["bytes=10-", "bytes=10-12", "bytes=-0"] {
        assert_eq!(p(hors, 10), Plage::Impossible, "{hors}");
    }
    for vide in ["bytes=0-", "bytes=-1", "bytes=0-0"] {
        assert_eq!(p(vide, 0), Plage::Impossible, "{vide}");
    }
    // Ce qui ne se comprend pas ne change rien, comme le veut HTTP.
    for faux in [
        "bytes=5-4",
        "bytes=-",
        "bytes=a-b",
        "bytes=a-",
        "bytes=-b",
        "bytes=+1-2",
        "lignes=1-2",
        "bytes=0-1,3-4",
        "bytes=1",
        "bytes=99999999999999999999-",
    ] {
        assert_eq!(p(faux, 10), Plage::Tout, "{faux}");
    }
}

#[test]
fn an_attachment_keeps_its_name() {
    assert_eq!(
        piece_jointe("a \"b\"\r\né%.pdf"),
        "attachment; filename=\"a _b_____.pdf\"; filename*=UTF-8''a%20%22b%22%0D%0A%C3%A9%25.pdf"
    );
}

/// Un contenu en mémoire, ou un vrai fichier s'il est `gros`.
fn contenu(nom: &str, octets: &[u8], gros: bool) -> Contenu {
    let corps = if gros {
        let mut f = tempfile::tempfile().unwrap();
        std::io::Write::write_all(&mut f, octets).unwrap();
        Corps::Fichier(f)
    } else {
        Corps::Octets(octets.to_vec())
    };
    Contenu {
        chemin: format!("docs/{nom}"),
        empreinte: "e1".into(),
        taille: octets.len() as u64,
        modifie: String::new(),
        ecriture: true,
        corps,
    }
}

async fn demander(c: Contenu, entetes: &[(&str, &str)]) -> (u16, HeaderMap, Vec<u8>) {
    let mut h = HeaderMap::new();
    for (n, v) in entetes {
        h.insert(HeaderName::try_from(*n).unwrap(), v.parse().unwrap());
    }
    let s = Service {
        politique: POLITIQUE,
        telecharger: false,
        sorte: None,
    };
    let r = servir(c, &h, &s);
    let (statut, entetes) = (r.status().as_u16(), r.headers().clone());
    let corps = to_bytes(r.into_body(), usize::MAX).await.unwrap();
    (statut, entetes, corps.to_vec())
}

#[tokio::test]
async fn a_file_is_served_whole_or_by_piece() {
    assert_eq!(MORCEAU, 65_536);
    // Trois morceaux et demi : le fil de l'eau passe d'un à l'autre.
    let octets: Vec<u8> = (0..MORCEAU * 7 / 2).map(|i| (i % 251) as u8).collect();
    let fin = octets.len() - 1;
    for gros in [false, true] {
        let c = || contenu("a.pdf", &octets, gros);
        let (s, h, corps) = demander(c(), &[]).await;
        assert_eq!((s, corps == octets), (200, true));
        assert_eq!(h["content-length"], octets.len().to_string());
        assert_eq!(h["content-type"], "application/pdf");
        assert_eq!(h["etag"], "\"e1\"");
        assert_eq!(h["accept-ranges"], "bytes");
        assert_eq!(h["x-content-type-options"], "nosniff");
        assert_eq!(h["content-security-policy"], POLITIQUE);
        assert!(!h.contains_key("content-range") && !h.contains_key("content-disposition"));

        let (d, f) = (MORCEAU - 5, 2 * MORCEAU + 5);
        let (s, h, corps) = demander(c(), &[("range", &format!("bytes={d}-{f}"))]).await;
        assert_eq!((s, corps == octets[d..=f]), (206, true));
        assert_eq!(
            h["content-range"],
            format!("bytes {d}-{f}/{}", octets.len())
        );
        assert_eq!(h["content-length"], (f - d + 1).to_string());
        let (s, _, corps) = demander(c(), &[("range", "bytes=-1")]).await;
        assert_eq!((s, corps), (206, vec![octets[fin]]));

        let apres = format!("bytes={}-", octets.len());
        let (s, h, corps) = demander(c(), &[("range", &apres)]).await;
        assert_eq!((s, corps.len()), (416, 0));
        assert_eq!(h["content-range"], format!("bytes */{}", octets.len()));
    }
}

#[tokio::test]
async fn a_known_file_is_not_sent_again() {
    let c = || contenu("a.txt", b"bonjour", false);
    for connue in ["\"e1\"", "W/\"e1\"", "\"x\", \"e1\"", "*"] {
        let (s, h, corps) = demander(c(), &[("if-none-match", connue)]).await;
        assert_eq!((s, corps.len()), (304, 0), "{connue}");
        assert_eq!(h["etag"], "\"e1\"");
    }
    let (s, h, _) = demander(c(), &[("if-none-match", "\"e2\"")]).await;
    assert_eq!(s, 200);
    assert_eq!(h["content-type"], "text/plain; charset=utf-8");
    // La suite d'un autre contenu ne se colle pas au début du premier.
    let suite = ("range", "bytes=3-");
    let (s, _, corps) = demander(c(), &[suite, ("if-range", "\"e2\"")]).await;
    assert_eq!((s, corps.as_slice()), (200, b"bonjour".as_slice()));
    let (s, _, corps) = demander(c(), &[suite, ("if-range", "\"e1\"")]).await;
    assert_eq!((s, corps.as_slice()), (206, b"jour".as_slice()));
}

#[tokio::test]
async fn a_file_cut_meanwhile_does_not_pass_for_whole() {
    let mut c = contenu("a.bin", b"abc", true);
    c.taille = 9;
    let s = Service {
        politique: POLITIQUE,
        telecharger: true,
        sorte: None,
    };
    let r = servir(c, &HeaderMap::new(), &s);
    assert!(
        r.headers()["content-disposition"]
            .to_str()
            .unwrap()
            .starts_with("attachment; filename=\"a.bin\"")
    );
    assert!(to_bytes(r.into_body(), usize::MAX).await.is_err());
}
