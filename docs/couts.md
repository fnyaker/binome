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

- `binome-prix` : les prix des modèles et le coût d'une tâche (§ 4). Rien ne s'en
  sert encore.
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

## 4. Le prix des modèles

La base d'une fonction à venir : qu'un agent voie ce que coûte chaque modèle
avant d'ouvrir un agent ou un fil. Rien n'est encore montré, ni téléchargé.

- **Source** : [models.dev](https://models.dev), licence MIT. Un tarif réduit aux
  fournisseurs directs des harness est livré, avec sa date et la notice :
  `crates/binome-prix/donnees/`. Pour le refaire :
  `curl -o /tmp/api.json https://models.dev/api.json`, puis
  `cargo run -p binome-prix --example reduire -- /tmp/api.json <AAAA-MM-JJ>`.
- **Le modèle** se retrouve d'après le harness et le nom qu'il annonce. Un nom
  inconnu ou ambigu n'a pas de prix : `default` de Claude Code, `auto` de Gemini,
  un modèle de Qwen Code (il ne dit pas qui le sert), un intermédiaire comme
  OpenRouter, un abonnement propre à un fournisseur. Un alias (`opus`) vaut la
  version la plus récente du tarif. Un modèle servi par le PC est gratuit, ce qui
  n'est pas « inconnu ».
- **Le coût** compte à part l'entrée neuve, le cache lu, le cache écrit et la
  sortie, en millionièmes de dollar, arrondi une fois au plus proche. Sans prix
  de cache, c'est celui de l'entrée.
- **La tâche moyenne** : 1 500 000 jetons relus du cache, 100 000 neufs et 20 000
  écrits par le modèle. À partir de 20 tours mesurés, leur moyenne la remplace ;
  en dessous, un seul long tour la fausserait. Un tour estimé ne compte pas, ni un
  tour d'avant que Binome garde les écritures de cache. Le coût se dit aussi par
  rapport au modèle de celui qui demande.
- **Limites** : c'est le prix de l'API, pas une facture ni ce qu'un abonnement
  consomme. Une tâche se compte au prix de base, alors que certains modèles
  coûtent plus cher au-delà d'une taille de contexte ; cette taille est donnée
  avec le coût. Deux modèles ne dépensent pas les mêmes jetons pour le même
  travail. Un tarif vieilli ignore les modèles sortis depuis.
