# Rôles des agents (chantier 16)

Un rôle dit à un agent ce qu'il fait dans l'équipe. Il s'écrit une fois, dans
les Réglages, et sert à tous les projets.

## 1. Pour l'humain

- **Réglages, « Rôles »** : un nom, une consigne, des droits, un modèle
  conseillé. Binome en propose cinq au départ : Architecte, Relecteur,
  Testeur, Avocat du diable, Chercheur ([recherche.md](recherche.md)). Ils se changent et se retirent comme les autres.
- **Réglages du projet, « Agents »** : le rôle de chaque agent. Un agent ajouté
  avec un rôle en prend le nom.
- **Modèle conseillé** : donné à l'agent avec le rôle, à l'instant où on le
  choisit. Il se change ensuite comme d'habitude ; changer le conseil ne touche
  pas aux agents qui ont déjà le rôle.
- **La consigne**, elle, suit : changée, chaque agent du rôle la reçoit à son
  prochain message, dans tous les projets.
- Un rôle retiré quitte les agents qui l'avaient ; ils gardent leur nom et leur
  modèle.

## 2. Lecture seule

Un rôle en lecture seule lit, discute, observe, pose des notes et regarde des
pages. Il peut ouvrir et ranger des fils. Il ne change ni les fichiers, ni les
cartes, ni Git, et ne lance ni recette ni flux.

- Ses outils Binome qui écrivent ne lui sont pas proposés, et sont refusés. La consigne
  générale, la même pour tous, en cite ; elle finit donc par nommer ceux que cet agent
  n'a pas (rôle, familles retirées, dossier à lui), pour qu'il ne les cherche pas.
  Pour retirer d'autres outils ou interdire des commandes à un seul agent, sans
  rôle, voir [securite.md](securite.md) § 2, « Droits des agents ».
- Dans un conteneur, le dossier du projet et les dossiers partagés sont montés en
  lecture seule.
- **Sur le PC, sans conteneur, rien ne l'impose** : la consigne le lui demande,
  et les demandes d'autorisation du harness restent.
- Le réglage « une copie pour chaque agent » est sans effet pour lui : il lit le
  projet tel qu'il est.

## 3. Pour l'agent

`lister_agents` donne le rôle de chacun, et les rôles disponibles. `ouvrir_fil`
prend un `role`, qui vaut dans ce fil seulement ([fils.md](fils.md)). Un fil ne
donne pas plus de droits : un agent en lecture seule n'y reçoit qu'un rôle en
lecture seule.

Une étape de flux prête un rôle à une copie de l'agent (`role`, voir
[flux.md](flux.md)) : un rôle des réglages, ou à défaut un rôle livré en lecture
seule, même retiré des réglages.

## 4. Moteur

`binome-store/src/roles.rs` (les rôles livrés, leurs bornes),
`binome-server/src/chat/roles.rs` (consigne et droits). Réglage `roles` au niveau
de l'application : `{ id, name, prompt, advised?, readOnly? }` ; un agent garde
l'id (`role`) dans `project.json`.
