"""Les documents d'une carte, vus de son back-end (docs/back-end.md § 5).

Un gros contenu ne passe pas dans un message : on le dépose, et le message
porte sa référence, { "document", "nom", "type", "taille" }.

    reference = binome.documents.deposer(octets, nom="mesures.csv", type="text/csv")
    octets = binome.documents.lire(reference)

`deposer_fichier` et `lire_dans` font de même sans charger le document en
mémoire. Une erreur est une `ErreurDocument`, avec un message prêt à montrer.
"""

import json
import os
import socket

PRISE = os.path.join(os.environ.get("BINOME_CARTE", "/run/carte"), "documents.sock")
MORCEAU = 64 * 1024


class ErreurDocument(Exception):
    """Un dépôt ou une lecture refusés."""


def deposer(contenu, nom="document", type=""):
    """Dépose un texte ou des octets ; rend la référence."""
    if isinstance(contenu, str):
        contenu = contenu.encode("utf-8")
        type = type or "text/plain"
    vue = memoryview(contenu).cast("B")
    morceaux = (vue[i : i + MORCEAU] for i in range(0, len(vue), MORCEAU))
    return _deposer(morceaux, len(vue), nom, type)


def deposer_fichier(chemin, nom=None, type=""):
    """Dépose un fichier du conteneur ; rend la référence."""
    with open(chemin, "rb") as fichier:
        taille = os.fstat(fichier.fileno()).st_size
        morceaux = iter(lambda: fichier.read(MORCEAU), b"")
        return _deposer(morceaux, taille, nom or os.path.basename(chemin), type)


def lire(reference):
    """Les octets d'un document."""
    return b"".join(_lire(reference))


def lire_dans(reference, chemin):
    """Écrit un document dans un fichier du conteneur."""
    with open(chemin, "wb") as fichier:
        for morceau in _lire(reference):
            fichier.write(morceau)


def _demander(prise, demande):
    prise.connect(PRISE)
    prise.sendall(json.dumps(demande).encode("utf-8") + b"\n")


def _repondre(flux):
    ligne = flux.readline()
    if not ligne:
        raise ErreurDocument("Binome a coupé la connexion.")
    reponse = json.loads(ligne)
    if "erreur" in reponse:
        raise ErreurDocument(reponse["erreur"])
    return reponse


def _deposer(morceaux, taille, nom, type):
    with socket.socket(socket.AF_UNIX) as prise:
        _demander(prise, {"op": "deposer", "nom": nom, "type": type, "taille": taille})
        for morceau in morceaux:
            prise.sendall(morceau)
        prise.shutdown(socket.SHUT_WR)
        with prise.makefile("rb") as flux:
            return _repondre(flux)


def _lire(reference):
    document = reference if isinstance(reference, str) else reference["document"]
    with socket.socket(socket.AF_UNIX) as prise:
        _demander(prise, {"op": "lire", "document": document})
        with prise.makefile("rb") as flux:
            reste = _repondre(flux)["taille"]
            while reste:
                morceau = flux.read(min(MORCEAU, reste))
                if not morceau:
                    raise ErreurDocument("Lecture interrompue.")
                reste -= len(morceau)
                yield morceau
