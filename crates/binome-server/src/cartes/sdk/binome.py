"""Le back-end d'une carte Binome, en Python (docs/back-end.md).

    import binome

    @binome.repondre_a("doubler")
    def doubler(donnees):
        return donnees * 2

La page de la carte appelle alors `await binome.backend.appeler("doubler", 21)`.
Chaque appel a son fil d'exécution : une fonction lente n'arrête pas les autres.
`async def` marche aussi. Aucune dépendance.
"""

import asyncio
import base64
import copy
import inspect
import itertools
import json
import os
import queue
import socket
import sys
import threading
import traceback
from concurrent.futures import ThreadPoolExecutor

import binome_documents as documents  # noqa: F401 : `binome.documents`
import binome_tunnel as _tunnel

DOSSIER = os.environ.get("BINOME_CARTE", "/run/carte")
_FICHIER = os.path.join(DOSSIER, "code", "principal.py")


class Erreur(Exception):
    """Ce que Binome, une autre carte ou un flux a refusé."""


_socket = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
_socket.connect(os.path.join(DOSSIER, "carte.sock"))
_lecture = _socket.makefile("r", encoding="utf-8", newline="\n")
_ecriture = threading.Lock()
_numeros = itertools.count(1)
_attentes = {}
_fonctions = {}
_abonnes = []
_repondeurs = {}
_etat_change = []
_fin = threading.Event()
_fils = ThreadPoolExecutor(max_workers=32, thread_name_prefix="appel")
# Les événements arrivent dans leur ordre, un à la fois.
_evenements = queue.Queue()


def _envoyer(message):
    ligne = json.dumps(message, ensure_ascii=False, separators=(",", ":")) + "\n"
    with _ecriture:
        _socket.sendall(ligne.encode())


def _operation(op, **args):
    n = next(_numeros)
    reponse = queue.Queue(1)
    _attentes[n] = reponse
    if _fin.is_set():
        raise Erreur("Binome a fermé la connexion.")
    try:
        _envoyer({"n": n, "op": op, "args": {c: v for c, v in args.items() if v is not None}})
        m = reponse.get()
    finally:
        _attentes.pop(n, None)
    if m.get("ok"):
        return m.get("valeur")
    raise Erreur(m.get("erreur") or "Refusé.")


def _signaler(e):
    lignes = [f.lineno for f in traceback.extract_tb(e.__traceback__) if f.filename == _FICHIER]
    if isinstance(e, SyntaxError) and e.filename == _FICHIER:
        lignes = [e.lineno]
    pile = "".join(traceback.format_exception(type(e), e, e.__traceback__))
    erreur = {"message": f"{type(e).__name__}: {e}", "pile": pile}
    if lignes and lignes[-1]:
        erreur["ligne"] = lignes[-1]
    try:
        _envoyer({"signal": "erreur", "erreur": erreur})
    except OSError:
        pass


def _faire(f, *args):
    r = f(*args)
    return asyncio.run(r) if inspect.isawaitable(r) else r


def _proteger(f, *args):
    try:
        _faire(f, *args)
    except Exception as e:
        traceback.print_exc()
        _signaler(e)


def _repondre_appel(n, nom, donnees):
    if nom not in _fonctions:
        # Le code finit peut-être de s'exécuter : elle va être déclarée.
        _pret.wait(10)
    f = _fonctions.get(nom)
    if f is None:
        connues = ", ".join(sorted(_fonctions)) or "aucune"
        _envoyer({"n": n, "ok": False, "erreur": f"Fonction inconnue du back-end : « {nom} ». Connues : {connues}."})
        return
    try:
        message = {"n": n, "ok": True, "valeur": _faire(f, donnees)}
        json.dumps(message)
    except Exception as e:
        traceback.print_exc()
        _signaler(e)
        message = {"n": n, "ok": False, "erreur": f"{type(e).__name__}: {e}"}
    _envoyer(message)


def _repondre_question(f, e):
    try:
        _operation("bus.repondre", appel=e["horodatage"], donnees=_faire(f, e.get("donnees")))
    except Exception as x:
        traceback.print_exc()
        _operation("bus.repondre", appel=e["horodatage"], erreur=str(x))


def _lire():
    try:
        for ligne in _lecture:
            m = json.loads(ligne)
            if m.get("op") == "appel":
                _fils.submit(_repondre_appel, m["n"], m["args"].get("nom"), m["args"].get("donnees"))
            elif "n" in m:
                attente = _attentes.get(m["n"])
                if attente:
                    attente.put(m)
            elif m.get("evenement") == "etat":
                etat._valeurs = m.get("etat") or {}
                for f in list(_etat_change):
                    _evenements.put((f, etat.lire()))
            elif m.get("evenement") == "bus":
                e = m["bus"]
                if e.get("appel"):
                    f = _repondeurs.get(e["sujet"])
                    if f:
                        _fils.submit(_repondre_question, f, e)
                else:
                    for a in list(_abonnes):
                        a.recevoir(e)
    except OSError:
        pass
    # La connexion est finie : Binome arrête la carte, ou s'arrête.
    _fin.set()
    for attente in list(_attentes.values()):
        attente.put({"ok": False, "erreur": "Binome a fermé la connexion."})


def _distribuer():
    while True:
        _proteger(*_evenements.get())


class _Abonne:
    def __init__(self, sujet, f):
        self.sujet, self.f, self.vu = sujet, f, 0
        self.arguments = len(inspect.signature(f).parameters)

    def recevoir(self, e):
        if e["sujet"] != self.sujet or e["horodatage"] <= self.vu:
            return
        self.vu = e["horodatage"]
        _evenements.put((self.f, *(e.get("donnees"), e)[: max(1, self.arguments)]))


class _Etat:
    """L'état partagé avec la page de la carte."""

    _valeurs = {}

    def lire(self, cle=None):
        return copy.deepcopy(self._valeurs if cle is None else self._valeurs.get(cle))

    def ecrire(self, cle, valeur):
        """64 Kio au plus par clé ; `None` la retire."""
        _operation("etat.ecrire", cle=cle, valeur=valeur)
        if valeur is None:
            self._valeurs.pop(cle, None)
        else:
            self._valeurs[cle] = copy.deepcopy(valeur)

    def sur_changement(self, f):
        """`f(etat)` à chaque changement, d'où qu'il vienne."""
        _etat_change.append(f)
        return f


class _Fichiers:
    """Les fichiers de `manifeste.fichiers` et `fichiersEcrits`."""

    def lire(self, chemin):
        """Un `str`, ou des `bytes` pour un binaire."""
        v = _operation("fichiers.lire", chemin=chemin)
        return v["texte"] if v["sorte"] == "texte" else base64.b64decode(v["base64"])

    def lister(self, motif):
        return _operation("fichiers.lister", motif=motif)

    def ecrire(self, chemin, contenu):
        if isinstance(contenu, str):
            return _operation("fichiers.ecrire", chemin=chemin, texte=contenu)
        return _operation("fichiers.ecrire", chemin=chemin, base64=base64.b64encode(contenu).decode())


class _Canevas:
    def lire(self, id):
        return _operation("canevas.lire", id=id)

    def modifier(self, id, champs):
        return _operation("canevas.modifier", id=id, champs=champs)


class _Flux:
    def lancer(self, nom, entree=None):
        return _operation("flux.lancer", nom=nom, entree=entree or {})


class _Memoire:
    def retenir(self, titre, texte, id=None):
        return _operation("memoire.retenir", titre=titre, texte=texte, id=id)


etat = _Etat()
fichiers = _Fichiers()
canevas = _Canevas()
flux = _Flux()
memoire = _Memoire()


def repondre_a(nom, f=None):
    """Déclare la fonction que la page appelle par `binome.backend.appeler(nom)`."""
    if f is None:
        return lambda g: repondre_a(nom, g)
    _fonctions[nom] = f
    return f


def emettre(sujet, donnees=None, portee=None):
    """Publie sur le bus (`manifeste.publie`)."""
    return _operation("bus.emettre", sujet=sujet, donnees=donnees, portee=portee)


def ecouter(sujet, f=None):
    """`f(donnees)` ou `f(donnees, evenement)`, d'abord avec la dernière valeur."""
    if f is None:
        return lambda g: ecouter(sujet, g)
    a = _Abonne(sujet, f)
    _abonnes.append(a)
    derniere = _operation("bus.ecouter", sujet=sujet)
    if derniere:
        a.recevoir(derniere)
    return f


def historique(sujet, nombre=100):
    return _operation("bus.historique", sujet=sujet, nombre=nombre)


def appeler(sujet, donnees=None, delai=None, portee=None):
    """Pose une question aux autres cartes ; `delai` en millisecondes."""
    r = _operation("bus.appeler", sujet=sujet, donnees=donnees, delai=delai, portee=portee)
    return r["donnees"]


def repondre(sujet, f=None):
    """Répond aux questions des autres cartes et des agents sur ce sujet."""
    if f is None:
        return lambda g: repondre(sujet, g)
    _repondeurs[sujet] = f
    _operation("bus.ecouter", sujet=sujet)
    return f


# `tunnel(nom, sur_message, sur_ouverture, sur_fermeture)` : des octets vers la page.
tunnel = _tunnel.tunnel
_tunnel.signaler = _signaler


def demander(question, agent=None):
    return _operation("demander", question=question, agent=agent)


_pret = threading.Event()
_tunnel.pret = _pret


def _attendre():
    _pret.set()
    _fin.wait()
    sys.stdout.flush()
    # Un fil encore occupé ne retient pas le conteneur.
    os._exit(0)


_depart = json.loads(_lecture.readline())
carte = _depart["carte"]
parametres = _depart["parametres"]
etat._valeurs = _depart["etat"]
threading.Thread(target=_lire, daemon=True).start()
threading.Thread(target=_distribuer, daemon=True).start()
