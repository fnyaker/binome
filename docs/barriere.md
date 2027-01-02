# Barrière renforcée

Un conteneur ordinaire partage le noyau Linux de la machine : une faille du noyau
suffit pour en sortir. Avec le réglage « Barrière renforcée » (`strongBarrier`,
application et projet, éteint par défaut), les conteneurs tournent dans
[gVisor](https://gvisor.dev), un programme qui répond aux appels système à la place
du noyau. C'est fait pour un projet dont on se méfie : un dépôt inconnu, des
paquets douteux.

Une petite machine virtuelle donnerait une barrière du même genre, mais elle
demande `/dev/kvm`, que beaucoup de serveurs loués n'ont pas. gVisor s'en passe,
et ne demande pas d'être administrateur pour lancer un conteneur.

## Installer

    sudo binome barriere            # installe, ou met à jour
    sudo binome barriere --essai    # montre seulement
    sudo binome barriere --retirer

La commande télécharge une version précise de gVisor, vérifie son empreinte, écrite
dans `installation/barriere.sh`, et la pose dans `/usr/local/bin`. Changer de
version : changer `VERSION` et les deux empreintes, puis relancer l'essai réel.

Il faut Podman, systemd, et un processeur x86_64 ou aarch64.

## Ce qui change

- `binome_agents::barriere::dresser` ajoute la barrière au moteur du projet. Agents,
  recettes, terminaux, Git, serveurs de langage, compilation du Rust et conversion
  des documents partent alors tous dans gVisor.
- S'il manque quelque chose, rien ne part et le message dit quoi faire. Binome ne
  revient jamais de lui-même à un conteneur ordinaire.
- gVisor ne sait pas poser de limites sans administrateur. Binome lance donc Podman
  par `systemd-run --user --scope`, qui porte la mémoire et les cœurs. Un conteneur
  qui dépasse sa mémoire est arrêté en entier, pas seulement le programme fautif.
- Le conteneur n'a que l'adresse locale (`network=none`) et sort par les sockets du
  filtre, comme les autres. `host-uds=all` lui permet d'ouvrir et de joindre des
  sockets dans les dossiers qu'il reçoit, et seulement là.
- Allumer ou éteindre le réglage relance les agents à leur prochain message.

## Limites

- Refusé, avec la raison : Docker, « Podman dans les conteneurs », « Machines
  virtuelles rapides », « Un conteneur par projet », « Sur le PC, sans conteneur », les services Compose, une application
  ouverte sur le bureau du PC.
- Un agent dont le projet a la barrière reste sur le serveur : un PC relié ou un
  worker ne la connaît pas encore.
- Avec le réseau « Illimité », le conteneur se sert du réseau de la machine à travers
  gVisor (`network=host`) : la barrière y est moins complète.
- Lire et écrire beaucoup de petits fichiers est bien plus lent : dix fois dans un
  essai de 300 fichiers, sur une machine simulée. Un lancement prend quelques
  secondes de plus.
- `free` montre la mémoire de la machine, pas la limite.
- La construction des images se fait toujours sans la barrière.
- gVisor protège du noyau, pas des failles du processeur, ni de ce que le projet a le
  droit de lire et d'envoyer.

## Tests

`cargo test -p binome-agents barriere`, `cargo test -p binome-server --test chat
barriere::` contre un faux moteur, et `installation/tests/lancer.sh barriere`. Avec un
vrai gVisor :

    cargo test -p binome-server --test chat barriere::a_real -- --ignored --nocapture

Essayé le 28 décembre 2026 sur une Debian 13 entière en machine virtuelle (Podman
5.4, gVisor 20261228), aussi sous les protections de `binome.service` : une recette, une
application montrée dans une carte et un agent d'essai, réseau filtré, limites
posées. Pas essayé : un vrai harness avec un compte, un navigateur ou une application
à fenêtre dans une carte, un processeur ARM, Fedora, Arch.
