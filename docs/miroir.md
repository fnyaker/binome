# Le miroir : le dossier d'un projet sur le PC

Le projet est au serveur, et nulle part ailleurs. Quand ses conteneurs tournent
sur un PC, ils travaillent dans un **miroir** de son dossier, tenu par Binome sur
ce PC. Un **échange** ramène au projet ce qui a changé sur le PC, puis y porte ce
qui a changé ailleurs.

C'est ainsi que travaille un agent sur un PC relié : [conteneurs-distants.md](conteneurs-distants.md).

## Un échange

Le serveur ouvre un flux vers le PC ([connecteur.md](connecteur.md)), mène
l'échange et le ferme. Tout passe par `binome-partage`
([partage-fils.md](partage-fils.md)) : un miroir est, pour lui, un fil dont le
dossier est ailleurs.

1. Le serveur dit ce qu'il a déjà. Le PC garde l'état de son miroir, et envoie
   seulement ce qui manque.
2. Le serveur réunit cet état et le projet, et écrit dans le projet.
3. Il renvoie le résultat, que le PC pose dans le miroir.

Un premier échange crée le miroir. Un miroir effacé est refait, et ne passe
jamais pour un projet que l'on aurait vidé. Si le serveur ne connaît plus un
miroir, l'ancien dossier reste à côté (`ancien-1`…) et un neuf est fait.

| Cas | Ce qui se passe |
| --- | --- |
| Changé des deux côtés, à des endroits différents | les deux se mélangent |
| Changé au même endroit | rien n'entre dans le projet ; les marques arrivent dans le miroir, l'agent règle, l'échange suivant fait entrer |
| Un fichier change pendant l'échange | quatre essais, puis il attend le suivant (`remis`) |
| La liaison coupe | rien n'est perdu ni posé à moitié ; l'échange suivant reprend |

La liaison est coupée à des dizaines d'endroits dans les tests : l'échange
suivant donne le même résultat que sans coupure.

## Qui l'appelle

- Serveur : `sur_un_flux(flux, |de, vers| echanger(&depot, id, projet, message,
  de, vers))`. `id` nomme le miroir dans le dépôt, un par machine : `pc-<nom>`.
  Un seul échange à la fois par miroir : c'est à l'appelant d'y veiller.
- PC : un `Poste` pour tout le programme, puis `sur_un_flux(flux, |de, vers|
  poste.servir(projet, de, vers))`. `poste.dossier(projet)` est le dossier à
  monter dans les conteneurs, une fois le premier échange fini.
- Quand : avant de lancer un conteneur, au début et à la fin de chaque tour,
  chaque minute d'un tour long, et au retour d'une machine qui a un miroir. Au
  serveur, `machines/miroirs.rs` tient le dépôt de chaque projet
  (`.partage/<projet>`) et un seul échange à la fois par machine et projet.

## Sécurité

- Le PC n'écrit que sous son dossier de miroirs : l'id du projet, qui vient du
  serveur, n'est accepté que s'il est un nom simple.
- Ce qui arrive est vérifié par `binome-partage` des deux côtés, et borné : 2 Gio
  par paquet, 4 Mio par message.
- Un `.env`, ou un fichier qui contient une valeur du coffre, ne part pas au PC.

## Limites

- Ce que `binome-partage` ne partage pas ne suit pas : dépendances installées,
  fichiers ignorés, secrets, dossiers vides. Le `.git` du projet non plus : un
  agent sur le PC n'a pas l'historique, et ne peut pas y faire de commit.
- Un paquet s'écrit en entier dans un fichier temporaire avant d'être lu ou
  envoyé : un réseau lent ne bloque pas les autres machines, mais il faut la
  place. Un premier envoi coupé reprend du début.
- Essayé sur une seule machine, pas encore entre deux vraies.
