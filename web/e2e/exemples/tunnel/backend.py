# Le back-end de l'exemple : une mesure toutes les 20 ms, à la fréquence que la
# page demande. En « direct », une page lente ne voit que la dernière.
import math
import struct
import time

from tunnel import tunnel

frequence = 1.0


def recu(octets):
    global frequence
    frequence = struct.unpack("<d", octets)[0]


mesures = tunnel("mesures", sur_message=recu)
debut = time.monotonic()
while True:
    t = time.monotonic() - debut
    points = [math.sin(2 * math.pi * frequence * (t + i / 200)) for i in range(200)]
    try:
        mesures.envoyer(struct.pack("<d200f", frequence, *points))
    except ConnectionError:
        pass  # personne n'écoute encore
    time.sleep(0.02)
