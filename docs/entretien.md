# Entretien : place sur le disque (chantier 19)

Réglages, rubrique « Entretien ». Rien ne s'y efface sans un geste de l'humain.

## 1. La place sur le disque

| Poste | Lignes | Ce qui reste toujours |
| --- | --- | --- |
| Images de conteneurs | une par image que Binome a construite, reconnue à son nom exact (`binome-<sorte>:<empreinte>`) | celle dont un conteneur, même arrêté, est fait |
| Modèles | ceux que Binome a téléchargés (voix, recherche par le sens), entiers ou non | celui qui se télécharge, et ceux que les réglages de l'application ou d'un projet emploient |
| Compilations et téléchargements | par projet : cache de Cargo, dossier personnel des recettes | les modules des cartes ; tout, si le projet travaille |
| Corbeille | un projet supprimé par ligne | |
| Sauvegardes | par projet : les automatiques, sauf la dernière | la dernière automatique, celles faites à la main ou avant une conversion ou une restauration |
| Versions des fichiers | par projet | la dernière mesure des fichiers ; tout, si le projet travaille |

« Nettoyer » dit d'abord ce qui sera perdu et ce que cela rend. La ligne est
relue juste avant d'effacer : si elle a disparu ou si elle sert entre-temps, le
moteur refuse et dit pourquoi. Un projet « travaille » quand un agent, une
recette, des tests ou un flux y est en marche, ou qu'un message y attend.

- Un fichier à plusieurs liens (les sauvegardes) n'est compté qu'une fois, et
  « rend » ne compte que ce que le disque retrouve vraiment.
- Vider un projet de la corbeille retire aussi ses secrets du trousseau ; si le
  trousseau ne répond pas, le projet reste.
- Une image n'est jamais retirée de force : le moteur de conteneurs a le
  dernier mot.
- Un appareil distant sans le droit « réglages » n'y a pas accès.

**API** : `GET /api/place`, `POST /api/place/nettoyer` `{ cle }` (409 : la ligne
sert, ou n'est plus là).

**Limites** : les images partagent des couches, en retirer une rend parfois
moins que sa taille. Les couches sans nom d'une vieille construction ne sont pas
listées, faute de savoir si elles sont à Binome : `podman image prune` les
retire. Les modèles d'un autre logiciel (VoxType, Ollama…) ne se nettoient pas
d'ici.

## Tests

`cargo test -p binome-store poids`, `-p binome-agents images`, `-p binome-server
entretien`, `web/src/entretien.test.ts`, `web/e2e/entretien.spec.ts`.
