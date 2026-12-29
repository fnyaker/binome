"""Essai de emballage.py : ce qui passe pour un simple emballage, et tout ce
qui n'en est pas un, qui se mute."""

import json
import pathlib
import subprocess
import sys
import tempfile
import unittest

sys.path.insert(0, str(pathlib.Path(__file__).parent))
from emballage import meme_fonction

# (avant, après) : seul l'emballage du texte change.
PAREILS = [
    ('fn f() -> S { "Bon".into() }', 'fn f() -> S { tr!("Bon").into() }'),
    ('fn f() -> S { "Bon".to_string() }', 'fn f() -> S {\n    tr!("Bon").into()\n}'),
    ('fn f() -> S { format!("{a} et {}", b(1)) }', 'fn f() -> S { tr!("{a} et {}", b(1)) }'),
    ('fn f() { g("Bon", 1) }', 'fn f() {\n    // Un mot.\n    g(\n        tr!("Bon"),\n        1,\n    )\n}'),
    ('fn f() -> S { TROP.into() }', 'fn f() -> S { dire(TROP).into() }'),
    ('fn f() { const A: &str = "Bon"; }', 'fn f() { const A: &str = texte!("Bon"); }'),
    ('fn f() { println!("Appel de {s}…"); }', 'fn f() { println!("{}", tr!("Appel de {s}…")); }'),
    ('fn f() { bail!("Non ({})", e.x()) }', 'fn f() { bail!("{}", tr!("Non ({})", e.x())) }'),
    ('fn f() { g("a \\\n     b") }', 'fn f() { g(tr!("a b")) }'),
]

# Quelque chose d'autre change, ou pourrait changer : dans le doute, on mute.
AUTRES = [
    ('fn f() -> S { "Bon".into() }', 'fn f() -> S { tr!("Bien").into() }'),
    ('fn f() -> S { "Bon jour".into() }', 'fn f() -> S { tr!("Bon  jour").into() }'),
    ('fn f() { if a { g("Bon") } }', 'fn f() { if !a { g(tr!("Bon")) } }'),
    ('fn f() { if a > 1 { g("Bon") } }', 'fn f() { if a >= 1 { g(tr!("Bon")) } }'),
    ('fn f() { g("Bon") }', 'fn f() { h(tr!("Bon")) }'),
    ('fn f() { g("Bon") }', 'fn f() { g(tr!("Bon")); h() }'),
    ('fn f() { g("Bon", 1) }', 'fn f() { g(tr!("Bon"), 2) }'),
    ('fn f() { g(format!("{} {}", a, b)) }', 'fn f() { g(tr!("{} {}", b, a)) }'),
    ('fn f() { g(format!("{a}", b), c) }', 'fn f() { g(tr!("{a}", b, c)) }'),
    ('fn f() { g(format!("{a}")) }', 'fn f() { g(tr!("a")) }'),
    ('fn f() { g("{a}") }', 'fn f() { g(tr!("{a}")) }'),
    ('fn f() -> S { x.into() }', 'fn f() -> S { x }'),
    ('fn f() -> S { x.y.to_string() }', 'fn f() -> S { x.y.into() }'),
    ('fn f() { dire(x) }', 'fn f() { redire(x) }'),
    ('fn f() { s.dire(x) }', 'fn f() { s.x }'),
    ('fn f() { trn!(n, "{n} mot", "{n} mots") }', 'fn f() { format!("{n} mots") }'),
    ('fn f(a: &\'a str) { g("Bon") }', 'fn f(a: &\'b str) { g(tr!("Bon")) }'),
    ("fn f() { g('\"', \"Bon\") }", "fn f() { g('/', tr!(\"Bon\")) }"),
    ('fn f() { g(r#"a "b" // c"#) }', 'fn f() { g(r#"a "b" // d"#) }'),
    ('fn f() { g("{}", h("Bon")) }', 'fn f() { g("Bon") }'),
    ('', 'fn f() { g(tr!("Bon")) }'),
    # La même fonction, une fois de plus : laquelle est la nouvelle ?
    ('fn f() { g("Bon") }', 'fn f() { g(tr!("Bon")) } mod b { fn f() { g(tr!("Bon")) } }'),
]


def fonction(source):
    """La première fonction d'une source."""
    i, niveau = source.index("{"), 0
    for j in range(i, len(source)):
        niveau += {"{": 1, "}": -1}.get(source[j], 0)
        if source[j] == "}" and niveau == 0:
            return source[: j + 1]
    raise ValueError(source)


class Emballage(unittest.TestCase):
    def test_seul_l_emballage_change(self):
        for avant, apres in PAREILS:
            with self.subTest(apres):
                self.assertTrue(meme_fonction(avant, apres, apres))
                # Autour, le fichier peut avoir changé.
                autour = f"use a;\n{apres}\nfn neuve() {{ 1 }}"
                self.assertTrue(meme_fonction(f"{avant}\nfn vieille() {{}}", autour, apres))

    def test_autre_chose_change(self):
        for avant, apres in AUTRES:
            with self.subTest(apres):
                f = fonction(apres) if "mod b" in apres else apres
                self.assertFalse(meme_fonction(avant, apres, f))

    def test_une_source_mal_lue_se_mute(self):
        for mal in ['fn f() { g("Bon', "fn f() { g(tr!(\"Bon\") }", "fn f() { /* "]:
            with self.subTest(mal):
                self.assertFalse(meme_fonction(mal, mal, mal))

    def test_la_commande(self):
        """Sur un vrai dépôt : la liste de cargo-mutants, et la branche d'avant."""
        with tempfile.TemporaryDirectory() as d:
            git = lambda *a: subprocess.run(["git", "-C", d, *a], check=True, capture_output=True)
            a = pathlib.Path(d, "a.rs")
            git("init", "-q", "-b", "main")
            git("config", "user.email", "essai@exemple.fr")
            git("config", "user.name", "Essai")
            a.write_text('fn f() -> S {\n    "Bon".into()\n}\nfn g() {\n    1\n}\n')
            git("add", ".")
            git("commit", "-qm", "avant")
            a.write_text('// Neuf.\nfn f() -> S {\n    tr!("Bon").into()\n}\nfn g() {\n    2\n}\n')
            pathlib.Path(d, "neuf.rs").write_text('fn n() {\n    tr!("Bon")\n}\n')

            def mutant(nom, fichier, debut, fin):
                f = {"span": {"start": {"line": debut, "column": 1}, "end": {"line": fin, "column": 2}}}
                return {"name": nom, "file": fichier, "function": f if debut else None}

            liste = [mutant("f1", "a.rs", 2, 4), mutant("f2", "a.rs", 2, 4), mutant("g", "a.rs", 5, 7)]
            liste += [mutant("hors", "a.rs", 0, 0), mutant("n", "neuf.rs", 1, 3)]
            commande = [sys.executable, pathlib.Path(__file__).with_name("emballage.py").resolve(), "main"]
            r = subprocess.run(commande, input=json.dumps(liste), capture_output=True, text=True, cwd=d, check=True)
            self.assertEqual(r.stdout, "f1\nf2\n")


if __name__ == "__main__":
    unittest.main()
