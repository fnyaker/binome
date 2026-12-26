# Coûts, budgets et carte Équipe (chantier 16)

Voir ce que coûte chaque agent, fixer un plafond, et garder un abonnement
presque épuisé pour l'humain.

## 1. Pour l'humain

- **La carte Équipe** s'ouvre par « Équipe et coûts », sous les agents, dans la
  barre de gauche ; elle se pose si le projet n'en a pas encore.
  - « Agents » : chaque sous-agent sous celui qui l'a créé, ce qu'il fait, ce
    qu'il a coûté, le bouton pause, et « Arrêter » pour un sous-agent.
  - « Coûts » : le projet et tous les projets, les budgets, ce qui reste des
    abonnements, puis la répartition par agent et par modèle.
  - La période (24 heures, 7 jours, 30 jours ou depuis le début) vaut pour les
    deux onglets.
- **Budget** : un plafond en dollars, en jetons ou en temps de travail, pour
  toute l'application (Réglages, « Coûts »), un projet ou un agent (réglages du
  projet, « Comportement »). Aucun au départ. Un budget ne s'hérite pas : chaque
  niveau a le sien et le premier atteint arrête l'agent. Il finit son tour, le
  fil dit pourquoi, et ses messages l'attendent. « Reprendre » remet le compteur
  de ce budget à zéro.
- **Alerte** : le fil prévient une fois, quand la dépense totale atteint 1 $ (se
  change, `0` : jamais).
- **Mode économie**, éteint au départ : à partir d'un pourcentage d'une limite
  de l'abonnement, l'agent répond toujours à l'humain, mais ce que les autres
  agents lui demandent attend le renouvellement. À ce moment, il demande avant de
  reprendre, sauf si « Reprendre seul au renouvellement » est coché.

## 2. D'où viennent les nombres

- Le coût est celui que le harness annonce. Avec un abonnement, c'est
  l'équivalent au prix de l'API, pas une facture. Claude Code le donne, Codex
  non : la carte écrit alors « coût inconnu », ou « au moins » pour une somme
  dont une part manque. Un plafond en dollars n'arrête donc pas un agent Codex :
  prendre les jetons ou le temps.
- Les jetons comptés sont ceux qui sont lus et écrits, sans ceux repris du
  cache. Si le harness n'en dit rien, Binome les estime d'après la longueur du
  texte et écrit « environ ».
- Les limites d'abonnement sont celles que le harness annonce, avec l'heure de
  l'annonce. Sans heure de renouvellement, le mode économie compte cinq heures.
- La dépense d'un agent retiré ou d'un projet supprimé reste comptée.

## 3. Moteur

- `binome-agents/src/depense.rs` : ce qu'annoncent les harness, `usage_update`,
  l'usage d'un tour et `quota/status_update`.
- `binome-store/src/conso.rs` : `consommation.sqlite`, une ligne par tour, pour
  toute l'application ; les réglages `budget`, `costAlert` (en centimes),
  `economyAt` (en %) et `economyResume`.
- `binome-server/src/chat/couts.rs` : compter un tour, freiner un agent, le
  relâcher.
- `GET /api/projects/{id}/couts?periode=` (`day`, `week`, `month`, `total`) et
  `DELETE /api/projects/{id}/agents/{agent}?par=<nom>`, pour un sous-agent
  seulement.
- Message `costs` vers l'interface : les coûts sont à relire.
- Une carte dont le manifeste dit `"equipe": true` est dessinée par
  `EquipeVue.tsx` ; ses calculs sont dans `equipe.ts`.
- Essayé avec le faux harness (`usage:`, `limite-abonnement:`), pas avec un vrai
  abonnement.
