use std::os::unix::fs::symlink;

use serde_json::json;

use super::*;
use crate::code::banc::{Banc, dit, refus};

fn du_disque(chemin: &str) -> Voulu {
    Voulu {
        chemin: chemin.into(),
        version: None,
        cote: Cote::Apres,
    }
}

fn de_version(chemin: &str, version: i64, cote: Cote) -> Voulu {
    Voulu {
        version: Some(version),
        cote,
        ..du_disque(chemin)
    }
}

fn octets(c: Contenu) -> Vec<u8> {
    match c.corps {
        Corps::Octets(o) => o,
        Corps::Fichier(mut f) => {
            let mut o = Vec::new();
            std::io::Read::read_to_end(&mut f, &mut o).unwrap();
            o
        }
    }
}

#[test]
fn a_file_is_shown_by_its_name_then_its_content() {
    for (nom, vue) in [
        ("a.md", Vue::Markdown),
        ("LISEZ.MARKDOWN", Vue::Markdown),
        ("a.pdf", Vue::Pdf),
        ("a.htm", Vue::Html),
        ("a.svg", Vue::Image),
        ("a.JPG", Vue::Image),
        ("a.tsv", Vue::Table),
        ("a.csv", Vue::Table),
        ("a.ods", Vue::Classeur),
        ("a.xlsm", Vue::Classeur),
        ("a.docx", Vue::Document),
        ("a.ppt", Vue::Document),
        ("a.opus", Vue::Audio),
        ("a.webm", Vue::Video),
        ("a.mmd", Vue::Mermaid),
        ("a.step", Vue::Modele),
        ("a.dxf", Vue::Modele),
        ("a.rs", Vue::Texte),
        ("Makefile", Vue::Texte),
        ("md", Vue::Texte),
        (".pdf.txt", Vue::Texte),
    ] {
        assert_eq!(Vue::de(nom, 3, b"abc"), vue, "{nom}");
    }
    // Ce qui devrait être du texte et n'en est pas ne s'ouvre pas.
    for nom in ["a.md", "a.mmd", "a.rs", "a.bin"] {
        assert_eq!(Vue::de(nom, 3, b"a\0c"), Vue::Autre, "{nom}");
        assert_eq!(Vue::de(nom, MAX_OUVERT, b"abc"), Vue::de(nom, 3, b"abc"));
        assert_eq!(Vue::de(nom, MAX_OUVERT + 1, b"abc"), Vue::Autre, "{nom}");
    }
    assert_eq!(Vue::de("a.pdf", MAX_OUVERT + 1, b"\0"), Vue::Pdf);
    assert_eq!(json!(Vue::Html), "html");
    assert_eq!(json!(Vue::Modele), "modele");
}

#[test]
fn a_type_never_lies_about_code() {
    assert_eq!(type_de("a.ts", Vue::Texte), "text/plain");
    assert_eq!(type_de("a.md", Vue::Markdown), "text/markdown");
    assert_eq!(type_de("a.zzz", Vue::Texte), "text/plain");
    assert_eq!(type_de("a.zzz", Vue::Autre), "application/octet-stream");
    assert_eq!(type_de("a.pdf", Vue::Pdf), "application/pdf");
    assert_eq!(type_de("a.mp4", Vue::Video), "video/mp4");
}

#[test]
fn a_file_says_what_it_is() {
    let b = Banc::new();
    b.poser("docs/a.md", "# A");
    let i = b.code.infos(&du_disque("/projet/docs/a.md")).unwrap();
    assert_eq!(
        json!(i),
        json!({
            "chemin": "docs/a.md", "existe": true, "vue": "markdown", "modele": null,
            "taille": 3, "empreinte": empreinte(b"# A"), "type": "text/markdown",
            "ecriture": true, "modifie": i.modifie
        })
    );
    let quand = OffsetDateTime::parse(&i.modifie, &Rfc3339).unwrap();
    let age = OffsetDateTime::now_utc() - quand;
    assert!((0..60).contains(&age.whole_seconds()), "{age}");
    // Pas encore là : ce qu'il sera, sans erreur.
    let i = b.code.infos(&du_disque("a.STEP")).unwrap();
    assert_eq!(
        (i.existe, i.vue, i.modele, i.empreinte.as_str(), i.ecriture),
        (false, Vue::Modele, Some("vue-3d"), "", false)
    );
    b.poser("/dossiers/Lus/a.txt", "x");
    let i = b.code.infos(&du_disque("/dossiers/Lus/a.txt")).unwrap();
    assert!(!i.ecriture, "en lecture seule");
    b.regler(|e| e.refus = Some("archivé".into()));
    assert!(!b.code.infos(&du_disque("docs/a.md")).unwrap().ecriture);
    assert_eq!(refus(b.code.infos(&du_disque("docs"))).0, 400);
    assert_eq!(refus(b.code.infos(&du_disque("../a"))).0, 400);
    let absent = refus(b.code.contenu(&du_disque("non.md")));
    assert_eq!(absent, (404, "Fichier introuvable : « non.md ».".into()));
}

#[test]
fn nothing_leaves_the_project() {
    let b = Banc::new();
    std::fs::write(b.d.path().join("dehors/secret"), "secret").unwrap();
    symlink(b.d.path().join("dehors"), b.p("trou")).unwrap();
    symlink(b.d.path().join("dehors/secret"), b.p("lien.txt")).unwrap();
    b.poser(".git/config", "x");
    b.poser("vrai.txt", "v");
    symlink("vrai.txt", b.p("dedans.txt")).unwrap();
    for c in ["trou/secret", "lien.txt", ".git/config", "a/.GIT/x"] {
        assert_eq!(refus(b.code.contenu(&du_disque(c))).0, 403, "{c}");
        assert_eq!(refus(b.code.infos(&du_disque(c))).0, 403, "{c}");
        assert_eq!(refus(b.code.classeur(&du_disque(c), "")).0, 403, "{c}");
        assert_eq!(refus(b.code.remplacer(c, b"x", "", "")).0, 403, "{c}");
    }
    let i = b.code.infos(&du_disque("dedans.txt")).unwrap();
    assert_eq!((i.chemin.as_str(), i.existe), ("vrai.txt", true));
    assert_eq!(
        std::fs::read(b.d.path().join("dehors/secret")).unwrap(),
        b"secret"
    );
}

#[test]
fn a_big_file_is_not_loaded() {
    let b = Banc::new();
    let juste = vec![1u8; MAX_OBJET as usize];
    b.poser("juste.bin", &juste);
    let c = b.code.contenu(&du_disque("juste.bin")).unwrap();
    assert!(matches!(c.corps, Corps::Octets(_)));
    b.poser("gros.mp4", [juste.as_slice(), b"\0"].concat());
    let c = b.code.contenu(&du_disque("gros.mp4")).unwrap();
    assert_eq!((c.taille, c.vue()), (MAX_OBJET + 1, Vue::Video));
    assert!(matches!(c.corps, Corps::Fichier(_)));
    assert!(c.empreinte.starts_with("gros-"), "{}", c.empreinte);
    assert_eq!(octets(c).len() as u64, MAX_OBJET + 1);
    // Son début suffit à savoir qu'un gros texte n'est pas une image.
    b.poser("gros.xyz", vec![b'a'; MAX_OBJET as usize + 1]);
    let c = b.code.contenu(&du_disque("gros.xyz")).unwrap();
    assert_eq!(c.debut().len(), DEBUT_TEXTE);
    assert_eq!(c.vue(), Vue::Autre);
}

#[test]
fn a_version_is_read_instead_of_the_disk() {
    let b = Banc::new();
    b.mesurer();
    b.enregistrer("a.md", "un", "Maître");
    let cree = b.versions()[0].id;
    b.poser("a.md", "deux");
    b.mesurer();
    let v = b.versions()[0].clone();
    let lu = |v: Voulu| b.code.contenu(&v).map(octets);
    assert_eq!(lu(de_version("a.md", v.id, Cote::Avant)).unwrap(), b"un");
    assert_eq!(lu(de_version("a.md", v.id, Cote::Apres)).unwrap(), b"deux");
    let i = b
        .code
        .infos(&de_version("a.md", v.id, Cote::Avant))
        .unwrap();
    assert_eq!(i.empreinte, empreinte(b"un"));
    assert_eq!((i.modifie, i.ecriture), (v.quand, false));
    // Avant sa création, il n'existait pas.
    let avant = de_version("a.md", cree, Cote::Avant);
    assert!(!b.code.infos(&avant).unwrap().existe);
    assert_eq!(refus(lu(avant)).0, 404);
    // Un fichier disparu garde ses versions.
    std::fs::remove_file(b.p("a.md")).unwrap();
    assert_eq!(lu(de_version("a.md", v.id, Cote::Apres)).unwrap(), b"deux");
    let ailleurs = refus(lu(de_version("b.md", v.id, Cote::Apres)));
    assert_eq!(ailleurs.1, "Cette version n'a pas changé ce fichier.");
    assert_eq!(refus(lu(de_version("a.md", 999, Cote::Apres))).0, 404);
}

#[test]
fn a_version_without_its_content_says_so() {
    let b = Banc::new();
    b.mesurer();
    b.poser("a.bin", vec![0u8; MAX_OBJET as usize + 1]);
    b.mesurer();
    let v = b.versions()[0].id;
    let (statut, texte) = refus(b.code.contenu(&de_version("a.bin", v, Cote::Apres)));
    assert_eq!(statut, 410);
    assert!(texte.starts_with("Le contenu de cette version n'a pas été gardé"));
}

#[test]
fn a_page_reads_its_folder_and_nothing_above() {
    let b = Banc::new();
    b.poser("secret.txt", "non");
    b.poser("site/index.html", "<p>");
    b.poser("site/css/a.css", "a");
    b.poser("site/.git/config", "non");
    b.poser("sitevoisin/x.txt", "non");
    b.poser("/dossiers/Docs/secret.txt", "non");
    symlink(b.p("secret.txt"), b.p("site/lien.txt")).unwrap();
    symlink(b.p("sitevoisin"), b.p("site/sous")).unwrap();
    symlink("css/a.css", b.p("site/bon.css")).unwrap();
    let page = du_disque("site/index.html");
    let lu = |d: &str| b.code.voisin(&page, d).map(octets);
    assert_eq!(lu("index.html").unwrap(), b"<p>");
    assert_eq!(lu("css/a.css").unwrap(), b"a");
    assert_eq!(lu("bon.css").unwrap(), b"a", "un lien dans le dossier");
    for (d, statut) in [
        ("../secret.txt", 400),
        ("css/../../secret.txt", 400),
        ("/secret.txt", 403),
        ("/dossiers/Docs/secret.txt", 403),
        ("lien.txt", 403),
        ("sous/x.txt", 403),
        (".git/config", 403),
        ("css", 400),
        ("non.css", 404),
    ] {
        assert_eq!(refus(lu(d)).0, statut, "{d}");
    }
    // À la racine du projet : tout le dossier de travail, pas les autres.
    b.poser("page.html", "<a>");
    let page = du_disque("page.html");
    let lu = |d: &str| b.code.voisin(&page, d).map(octets);
    assert_eq!(lu("secret.txt").unwrap(), b"non");
    assert_eq!(refus(lu("/dossiers/Docs/secret.txt")).0, 403);
    assert_eq!(refus(lu("dossiers/Docs/secret.txt")).0, 404);
    // Une ancienne version de la page, avec les voisins d'aujourd'hui.
    b.mesurer();
    b.enregistrer("site/index.html", "<neuf>", "Maître");
    let v = b.versions()[0].id;
    let ancienne = de_version("site/index.html", v, Cote::Avant);
    let lu = |d: &str| b.code.voisin(&ancienne, d).map(octets);
    assert_eq!(lu("index.html").unwrap(), b"<p>");
    assert_eq!(lu("css/a.css").unwrap(), b"a");
}

#[test]
fn a_file_is_replaced_only_if_it_is_still_the_same() {
    let b = Banc::new();
    b.poser("a.pdf", b"\0un");
    b.mesurer();
    b.annonces();
    let base = empreinte(b"\0un");
    // Avant de calculer : le chemin au propre, et si quelque chose y est déjà.
    let ecrire = |c| b.code.peut_ecrire(c).unwrap();
    assert_eq!(ecrire("./a.pdf"), ("a.pdf".into(), true));
    assert_eq!(ecrire("neuf/b.pdf"), ("neuf/b.pdf".into(), false));
    assert_eq!(refus(b.code.peut_ecrire(".git/config")).0, 403);
    let r = b.code.remplacer("a.pdf", b"\0deux", &base, "Maître");
    assert_eq!(r.unwrap().empreinte, empreinte(b"\0deux"));
    assert_eq!(b.dites(), ["Maître : Modifie a.pdf [modifie a.pdf +0 -0]"]);
    assert_eq!(b.annonces(), [dit(&["a.pdf"])]);
    // Le disque a changé depuis ; rien n'est écrit.
    let (statut, texte) = refus(b.code.remplacer("a.pdf", b"\0trois", &base, ""));
    assert_eq!(statut, 409);
    assert!(texte.contains("a changé entre-temps"), "{texte}");
    assert_eq!(std::fs::read(b.p("a.pdf")).unwrap(), b"\0deux");
    assert_eq!(refus(b.code.remplacer("non.pdf", b"x", &base, "")).0, 409);
    assert_eq!(refus(b.code.remplacer("a.pdf", b"x", "", "")).0, 409);
    // Sans base, il se crée.
    b.code
        .remplacer("neuf/b.pdf", b"\0b", "", "Maître")
        .unwrap();
    assert_eq!(b.dites()[0], "Maître : Crée b.pdf [cree neuf/b.pdf +0 -0]");
    // Là où l'on n'écrit pas.
    b.poser("/dossiers/Lus/a.pdf", "x");
    let base = empreinte(b"x");
    let lus = b.code.remplacer("/dossiers/Lus/a.pdf", b"y", &base, "");
    assert_eq!(refus(lus).0, 403);
    assert_eq!(refus(b.code.remplacer("neuf", b"y", "", "")).0, 400);
    b.regler(|e| e.refus = Some("archivé".into()));
    let base = empreinte(b"\0deux");
    let r = refus(b.code.remplacer("a.pdf", b"y", &base, ""));
    assert_eq!(r, (403, "archivé".into()));
    assert_eq!(std::fs::read(b.p("a.pdf")).unwrap(), b"\0deux");
}

#[test]
fn a_big_replacement_is_noted_without_its_content() {
    let b = Banc::new();
    b.poser("a.bin", b"\0");
    b.mesurer();
    b.code.nouveautes("a1");
    let gros = vec![0u8; MAX_OBJET as usize + 1];
    let r = b
        .code
        .remplacer("a.bin", &gros, &empreinte(b"\0"), "Maître");
    let e = r.unwrap().empreinte;
    assert_eq!(e, b.code.infos(&du_disque("a.bin")).unwrap().empreinte);
    assert_eq!(b.dites(), ["Maître : Modifie a.bin [modifie a.bin +0 -0]"]);
    assert!(!b.versions()[0].fichiers[0].garde);
    // La mesure suivante n'y voit pas un changement venu d'ailleurs.
    std::thread::sleep(std::time::Duration::from_millis(60));
    b.mesurer();
    assert_eq!(b.versions().len(), 1);
    // Les agents sauront que l'humain y a touché.
    let notes = b.code.nouveautes("a1");
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].chemin, "a.bin");
    // Et l'on peut repartir de là.
    b.code.remplacer("a.bin", b"\0petit", &e, "Maître").unwrap();
    let limite = vec![0u8; MAX_OBJET as usize];
    let r = b
        .code
        .remplacer("a.bin", &limite, &empreinte(b"\0petit"), "");
    assert_eq!(r.unwrap().empreinte, empreinte(&limite));
}

#[test]
fn the_last_changed_files_come_first() {
    let b = Banc::new();
    b.poser(".gitignore", "ecarte\n");
    b.poser("ecarte", "x");
    for i in 0..RECENTS {
        b.poser(&format!("f{i:02}"), "x");
    }
    std::thread::sleep(std::time::Duration::from_millis(30));
    b.poser("/dossiers/Lus/dernier.md", "x");
    let r = b.code.recents().unwrap();
    assert_eq!(r.len(), RECENTS);
    assert_eq!(r[0].chemin, "/dossiers/Lus/dernier.md");
    assert!(OffsetDateTime::parse(&r[0].quand, &Rfc3339).is_ok());
    assert!(r.iter().all(|f| f.chemin != "ecarte"));
    assert!(r.windows(2).all(|d| d[0].quand >= d[1].quand));
}
