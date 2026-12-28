# Pannes, modèles de secours et pause (chantier 16)

Un agent qui tombe en panne ne doit ni s'arrêter en silence, ni insister sans
fin. Binome relance son harness, passe à un modèle de secours s'il y en a un,
et dit dans le fil ce qui s'est passé.

## 1. Pour l'humain

- **Le harness plante** (il s'arrête, ou ne répond plus) : Binome le relance et
  reprend le tour. Le fil le dit, avec la cause. « Relances d'un harness qui
  plante » règle combien de fois par tour : une au départ, `0` pour jamais.
- **Le modèle échoue**, ou a atteint sa limite, ou le harness ne se relève pas :
  l'agent passe au premier de ses « Modèles de secours » qui marche. La liste est
  vide au départ : rien ne part vers un autre fournisseur sans que l'humain
  l'ait choisi. Un secours peut venir d'un autre harness.
- Tant qu'il tourne sur un secours, l'agent le montre à côté de son nom, avec
  « Revenir au sien ». Sinon il réessaie son modèle après un délai (« Retour au
  premier modèle », une heure au départ, `0` : seulement à la demande).
- **Sa machine est éteinte** (voir [machines.md](machines.md) § 2) : il passe de
  même à un modèle de secours, et reprend le sien quand elle revient. Sans
  secours, il l'attend.
- **Rien ne marche** : l'agent s'arrête, et le fil donne la dernière cause. Au
  message suivant, il repart de son propre modèle.
- **Pause** : le bouton à côté du nom d'un agent. Il finit son tour, puis ce
  qu'on lui écrit, ou ce qu'un autre agent lui écrit, l'attend. « Reprendre »
  lui donne tout, dans l'ordre. La pause survit à un redémarrage de Binome, pas
  les messages qui l'attendaient : ils restent dans le fil, à lui redire.
  L'arrêt d'urgence, lui, coupe tout de suite.

Un budget atteint ou le mode économie mettent aussi un agent en pause : voir
[couts.md](couts.md).

Les trois réglages existent aux trois niveaux, application, projet et agent.

## 2. Pour l'agent

- Relancé ou relayé en plein tour, il reçoit les mêmes messages, avec ce que le
  premier essai avait déjà fait et écrit. Il lui est demandé de vérifier l'état
  des fichiers et du canevas avant de continuer.
- Un modèle de secours prend une session neuve, et la fin du fil avec elle.

## 3. Ce qui n'est pas relancé

Un tour arrêté par l'humain, une connexion requise (le fil propose de se
connecter) sans modèle de secours, et un harness absent du PC sans modèle de
secours : ces pannes ont besoin de l'humain.

## 4. Moteur

- `binome-store/src/secours.rs` : les réglages `harnessRestarts` (0 à 5),
  `modelFallback` (8 au plus, un doublon est sauté) et `fallbackReturn` (en
  minutes).
- `binome-server/src/chat/pannes.rs` : un tour et ses essais, le modèle en
  service, la pause.
- `POST /api/projects/{id}/agents/{agent}/pause` `{ "pause": bool }` et
  `POST /api/projects/{id}/agents/{agent}/premier-modele`.
- Le modèle de secours en service vit en mémoire ; la pause est gardée avec le
  projet (`pauses`).
- Messages `agentFallback` et `agentPause` vers l'interface.
- Essayé avec le faux harness (`limite:<modèle>`, `plante:<fichier>`), pas avec
  une vraie limite d'abonnement.
