# Carte Terminal

Un vrai terminal, pour l'humain, dans une carte du canevas. Palette (Ctrl+K), « Ouvrir un terminal », ou le modèle de carte « Terminal ».

## 1. Où il s'ouvre

La carte demande où, à chaque fois :

| Lieu | Ce que c'est | Quand |
| --- | --- | --- |
| Conteneur du projet | un conteneur neuf, comme celui d'une recette : même image, même réseau filtré, mêmes limites, mêmes secrets du projet | les conteneurs ne sont pas coupés |
| Conteneur d'un agent | un shell de plus dans le conteneur qui tourne déjà | l'agent en a un en marche |
| Sur ce PC | le shell de l'humain, avec tous ses droits ; les variables `BINOME_*` en sont retirées | réglage « Terminal sur le PC, hors conteneur » (`terminalPc`, coupé par défaut, application ou projet), puis un accord à chaque ouverture |

## 2. Qui l'ouvre

L'humain seul. Aucun outil ne le montre aux agents, et ni leur jeton ni celui d'une carte n'ouvre ses routes. Ce que lance un agent se lit dans le fil, pas ici.

Un appareil distant n'y a droit que si « Peut ouvrir un terminal » est coché pour lui, sur le PC ([acces-distant.md](acces-distant.md)). Retirer ce droit coupe ses connexions.

## 3. Vie d'un terminal

- **Il dure.** Recharger la page, ou l'ouvrir ailleurs, le retrouve avec son dernier mégaoctet de sortie. Deux pages voient le même terminal ; la dernière redimensionnée donne sa taille.
- **Il finit** par `exit`, « Fermer » (un second appui confirme), la carte supprimée, l'arrêt d'urgence, l'archivage, la fermeture du projet ou de Binome, ou le réglage du PC coupé. Tout ce qu'il a lancé finit avec lui, tâches de fond comprises : il reçoit HUP, puis KILL deux secondes après.
- Terminé, il reste lisible, et la carte en propose un autre. Rien ne se rouvre seul.
- Un projet archivé ou en lecture seule n'en ouvre aucun. Huit au plus par projet.
- Le journal d'audit note l'ouverture et la fin (lieu et personne), jamais ce qui est tapé ou affiché.

**Clavier.** Ctrl+C copie s'il y a du texte choisi, sinon interrompt ; Ctrl+Maj+C copie toujours ; Ctrl+V colle ; Maj+Échap rend le clavier au canevas ; le raccourci d'arrêt d'urgence passe toujours. Au téléphone, une rangée de touches donne Échap, Tab, Ctrl+C, Ctrl+D et les flèches.

## 4. API

Jeton de l'interface exigé.

| Route | Effet |
| --- | --- |
| `GET /api/projects/{id}/terminal/{carte}` | `{ conteneur, raison, agents: [{ id, nom }], pc }` : les lieux possibles |
| `POST` même adresse, `{ lieu: { sorte: "projet" \| "agent" \| "pc", id? }, accord, cols, rows }` | ouvre ; 409 et la raison, sinon |
| `DELETE` même adresse | ferme et oublie |
| `GET /ws/projects/{id}/terminal/{carte}` | binaire dans les deux sens ; le moteur dit aussi `{ t: "etat", terminal }`, `{ t: "rejoue" }` (le passé commence) et `{ t: "direct" }` (il est fini) ; la page dit `{ cols, rows }` |

Moteur : `crates/binome-server/src/terminal/` (PTY par `pty-process`). Interface : `web/src/terminal.ts`, `web/src/components/TerminalVue.tsx` (la carte) autour de `TerminalEcran.tsx` (`@xterm/xterm`, chargé avec le premier terminal).

Le relais (`terminal/api.rs::relayer`) et `TerminalEcran.tsx` servent aussi à se connecter à un harness depuis les Réglages ([harness-serveur.md](harness-serveur.md) § 4).

## 5. Limites

- Essayé avec un faux moteur de conteneurs, jamais avec un vrai Podman ou Docker.
- Linux seulement pour la fin des tâches de fond (`/proc`).
- Le conteneur du projet disparaît avec le terminal : ce qui est installé hors du dossier du projet et de son cache est perdu.
