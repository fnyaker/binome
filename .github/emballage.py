#!/usr/bin/env python3
"""Les mutants des fonctions dont seul l'emballage du texte a changé.

Traduire Binome a entouré des milliers de textes de `tr!`, `texte!` ou `dire`
sans toucher au reste de leur fonction. Sur la PR qui le fait, ci.yml ne remute
pas ces fonctions : elles sont celles de `main`, que la mutation complète de
chaque nuit couvre.

    emballage.py <branche d'avant> < liste.json

`liste.json` vient de `cargo mutants --list --json`. Écrit le nom des mutants à
sauter, un par ligne. Dans le moindre doute, un mutant n'y est pas.
"""

import json
import re
import subprocess
import sys

JETON = re.compile(
    r"""(?P<blanc>\s+|//[^\n]*)
      | (?P<bloc>/\*)
      | (?P<brut>[bc]?r(?P<dieses>\#*)".*?"(?P=dieses))
      | (?P<texte>[bc]?"(?:[^"\\]|\\.)*")
      | (?P<lettre>b?'(?:[^'\\\n]|\\[^\n][^'\n]*)')
      | (?P<vie>'\w+)
      | (?P<mot>\w+)
      | (?P<signe>[^\s"'])
    """,
    re.X | re.S,
)
OUVRE, FERME = "([{", ")]}"
# Leur premier argument est un texte à trous, comme celui de `format!`.
A_TROUS = {"println", "eprintln", "print", "eprint", "bail", "anyhow", "panic"}


class Illisible(Exception):
    pass


def jetons(source):
    out, i = [], 0
    while i < len(source):
        m = JETON.match(source, i)
        # Un commentaire /* */ peut en contenir d'autres : trop rare pour le lire.
        if not m or m["bloc"]:
            raise Illisible(source[i : i + 20])
        if m["texte"]:
            # Un saut de ligne échappé ne se voit pas dans le texte.
            out.append(re.sub(r"((?:^|[^\\])(?:\\\\)*)\\\n\s*", r"\1", m["texte"]))
        elif m["blanc"] is None:
            out.append(m[0])
        i = m.end()
    return out


def fin_du_groupe(js, i):
    """Où se ferme la parenthèse ouverte en `i`."""
    pile = []
    for j in range(i, len(js)):
        if js[j] in OUVRE:
            pile.append(FERME[OUVRE.index(js[j])])
        elif js[j] in FERME:
            if pile.pop() != js[j]:
                break
            if not pile:
                return j
    raise Illisible(" ".join(js[i : i + 8]))


def est_texte(j):
    return j.endswith('"')


def deballer(js):
    """Les mêmes jetons, l'emballage des textes ôté."""
    out, i = [], 0
    while i < len(js):
        j, suite = js[i], js[i + 1 : i + 3]
        appel = suite == ["!", "("]
        if j in ("tr", "format", "texte") and appel:
            fin = fin_du_groupe(js, i + 2)
            dedans = deballer(js[i + 3 : fin])
            seul = len(dedans) == 1 and est_texte(dedans[0]) and "{" not in dedans[0]
            # `format!` et `tr!` ne se confondent que remplis de la même façon.
            out += dedans if seul and j != "format" or j == "texte" else ["format", "!", "(", *dedans, ")"]
            i = fin + 1
        elif j == "dire" and suite[:1] == ["("] and js[i - 1 : i] not in (["."], ["fn"], [":"]):
            fin = fin_du_groupe(js, i + 1)
            out += deballer(js[i + 2 : fin])
            i = fin + 1
        elif j in A_TROUS and appel and js[i + 3 : i + 8] == ['"{}"', ",", "tr", "!", "("]:
            fin, fin_tr = fin_du_groupe(js, i + 2), fin_du_groupe(js, i + 7)
            if [x for x in js[fin_tr + 1 : fin] if x != ","]:
                raise Illisible(j)
            out += [j, "!", "(", *deballer(js[i + 8 : fin_tr]), ")"]
            i = fin + 1
        elif j in FERME and out and out[-1] == ",":
            out[-1] = j
            i += 1
        elif j == "." and js[i + 2 : i + 4] == ["(", ")"] and suite[0] in ("into", "to_string", "to_owned") and texte_fini(out):
            i += 4
        else:
            out.append(j)
            i += 1
    return out


def texte_fini(out):
    """Ce qui précède est-il un texte, entre guillemets ou rempli ?"""
    if not out:
        return False
    if est_texte(out[-1]):
        return True
    if out[-1] != ")":
        return False
    niveau = 0
    for i in range(len(out) - 1, -1, -1):
        niveau += (out[i] == ")") - (out[i] == "(")
        if niveau == 0:
            return out[max(i - 2, 0) : i] == ["format", "!"]
    return False


def combien(fonction, js):
    n = len(fonction)
    return sum(js[i : i + n] == fonction for i in range(len(js) - n + 1) if js[i] == fonction[0])


def meme_fonction(avant, apres, fonction):
    """`fonction`, prise dans le fichier `apres`, est-elle déjà dans `avant`, à
    l'emballage de ses textes près ?"""
    try:
        f, a, b = (deballer(jetons(s)) for s in (fonction, avant, apres))
        fin_du_groupe(["(", *f, ")"], 0)
    except (Illisible, IndexError):
        return False
    return bool(f) and combien(f, a) == combien(f, b) > 0


def a_sauter(liste, avant):
    """`avant(fichier)` : le fichier dans la branche d'avant, `None` s'il est neuf."""
    vus = {}
    for m in liste:
        if not m.get("function"):
            continue
        debut, fin = (m["function"]["span"][k]["line"] for k in ("start", "end"))
        cle = (m["file"], debut, fin)
        if cle not in vus:
            vieux = avant(m["file"])
            with open(m["file"], encoding="utf8") as f:
                neuf = f.read()
            fonction = "\n".join(neuf.split("\n")[debut - 1 : fin])
            vus[cle] = vieux is not None and meme_fonction(vieux, neuf, fonction)
        if vus[cle]:
            yield m["name"]


def main():
    branche = sys.argv[1]

    def avant(fichier):
        r = subprocess.run(["git", "show", f"{branche}:{fichier}"], capture_output=True, text=True)
        return r.stdout if r.returncode == 0 else None

    for nom in a_sauter(json.load(sys.stdin), avant):
        print(nom)


if __name__ == "__main__":
    main()
