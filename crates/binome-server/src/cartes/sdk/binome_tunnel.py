"""Les tunnels d'un back-end de carte (docs/back-end.md, § 4) : des octets vers
la page de la carte, ou vers les cartes qui déclarent le même nom.

    import binome

    def recu(octets):
        t.envoyer(octets)

    t = binome.tunnel("ecran", sur_message=recu)

`from binome_tunnel import tunnel` marche aussi, sans le reste de la bibliothèque. Les fonctions sont appelées dans un fil à part, l'une après l'autre. Un tunnel
coupé se rouvre tout seul ; rien n'est rejoué. Le programme vit tant qu'un
tunnel n'est pas fermé.
"""

import os
import socket
import struct
import threading
import time
import traceback

# Où le moteur écoute ; `BINOME_CARTE` le change, pour essayer hors conteneur.
DOSSIER = os.environ.get("BINOME_CARTE", "/run/carte")
LONGUEUR_MAX = 16 * 1024 * 1024
_REPRISE = (0.05, 2.0)
# Reçoit aussi les erreurs des fonctions ; `binome` y met la sienne, qui les
# donne à l'agent qui a écrit la carte.
signaler = None
# Le code de la carte est fini : `t = tunnel(...)` a rangé son tunnel. `binome` y
# met le sien ; sinon, la première fonction attend `_PATIENCE` secondes.
pret = threading.Event()
_PATIENCE = 1.0


class Tunnel:
    def __init__(self, nom, sur_message=None, sur_ouverture=None, sur_fermeture=None):
        self.nom = nom
        self.sur_message = sur_message
        self.sur_ouverture = sur_ouverture
        self.sur_fermeture = sur_fermeture
        self._chemin = os.path.join(DOSSIER, "tunnel-" + nom.replace("/", "-") + ".sock")
        self._prise = None
        self._ferme = threading.Event()
        self._ecriture = threading.Lock()
        self._attendu = False
        threading.Thread(target=self._vivre, name="tunnel " + nom).start()

    def envoyer(self, octets):
        """Envoie un message. Attend si l'autre bout ne suit pas (« complet »).
        ConnectionError si le tunnel n'est pas ouvert."""
        octets = bytes(octets)
        if len(octets) > LONGUEUR_MAX:
            raise ValueError("Un message fait 16 Mio au plus.")
        with self._ecriture:
            prise = self._prise
            if prise is None:
                raise ConnectionError("Le tunnel « %s » n'est pas ouvert." % self.nom)
            prise.sendall(struct.pack(">I", len(octets)) + octets)

    def fermer(self):
        """Ferme pour de bon ; `sur_fermeture` n'est pas appelée."""
        self._ferme.set()
        prise = self._prise
        if prise is not None:
            try:
                prise.shutdown(socket.SHUT_RDWR)
            except OSError:
                pass

    def _vivre(self):
        attente = _REPRISE[0]
        while not self._ferme.is_set():
            prise = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
            debut = time.monotonic()
            try:
                prise.connect(self._chemin)
                self._prise = prise
                self._appeler(self.sur_ouverture)
                self._lire(prise)
            except OSError:
                pass
            ouvert, self._prise = self._prise is not None, None
            prise.close()
            if ouvert and not self._ferme.is_set():
                self._appeler(self.sur_fermeture)
            # Une connexion refusée aussitôt ne se redemande pas en boucle.
            attente = _REPRISE[0] if time.monotonic() - debut > 1 else min(attente * 2, _REPRISE[1])
            self._ferme.wait(attente)

    def _lire(self, prise):
        # `fermer` a pu passer avant que la prise soit connue.
        while not self._ferme.is_set():
            tete = self._prendre(prise, 4)
            message = tete and self._prendre(prise, struct.unpack(">I", tete)[0])
            if message is None:
                return
            self._appeler(self.sur_message, message)

    @staticmethod
    def _prendre(prise, n):
        """n octets, ou None si la connexion finit avant."""
        recus = bytearray()
        while len(recus) < n:
            morceau = prise.recv(min(n - len(recus), 1 << 18))
            if not morceau:
                return None
            recus += morceau
        return bytes(recus)

    def _appeler(self, f, *args):
        """Une erreur de la fonction se lit dans le journal et dans la carte, sans
        couper le tunnel."""
        if f is None:
            return
        if not self._attendu:
            # Un code qui tourne en boucle ne finit jamais : une fois suffit.
            pret.wait(_PATIENCE)
            self._attendu = True
        try:
            f(*args)
        except Exception as e:
            traceback.print_exc()
            if signaler:
                signaler(e)


tunnel = Tunnel
