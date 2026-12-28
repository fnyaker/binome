# L'écran d'un projet

- **Rouvrir là où on était** : le navigateur garde le canevas et le document
  ouverts, la vue de chaque canevas et le message en cours. Disparus entre-temps,
  ils ramènent au canevas principal. Au téléphone, un document ne se rouvre pas
  seul : il couvrirait la vue choisie.
- **L'onglet** porte le nom du projet et, entre parenthèses, ce qui attend :
  messages non lus, autorisations, avis, questions des flux. Une réponse arrivée
  pendant que l'onglet était caché compte comme non lue.
- **Couleurs** (`web/src/couleurs.ts`) : chaque acteur garde celle de son
  identifiant ; déjà prise dans le projet, il prend la suivante. Les agents
  passent d'abord : ils ont la même sur tous les appareils.
- **Premier agent** : un projet sans agent propose dans le fil les harness
  connectés ; un clic l'ajoute.
- **Documents** : l'œil montre le Markdown mis en forme, le crayon revient au
  texte. Le choix vaut pour tous les documents, sur ce navigateur.
- **Raccourcis** (`web/src/actions.ts`) : la touche « ? », ou « Raccourcis
  clavier » dans les options du canevas, les montre tous, ceux des réglages
  compris. Un raccourci neuf s'y ajoute. Réglages, « Raccourcis clavier », les
  change ([reperes.md](reperes.md) § 1).
- **Se repérer** ([reperes.md](reperes.md)) : la minicarte près du zoom, les
  signets dans la barre latérale (« Garder cette vue… »), les cadres (Ctrl+G) et
  les liens entre cartes.
- **Aller à une carte** : double-clic sur son en-tête, ou Maj+2 pour les éléments
  choisis. Le clic droit propose aussi « Demander à l'agent ».
