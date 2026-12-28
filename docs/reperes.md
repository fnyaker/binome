# Se repérer et agir vite : palette, cadres, liens, temps, croquis (chantier 18)

Un grand projet a des dizaines de cartes sur plusieurs canevas. Ici : trouver
et faire n'importe quoi au clavier, garder le canevas lisible, voir ce qui est
relié, revenir sur ce qui s'est passé, dessiner pour se faire comprendre.

## 1. La palette (Ctrl+K)

Une fenêtre avec un champ. Vide : les derniers endroits ouverts, puis les
actions courantes. On tape : les résultats arrivent par groupes, dans cet
ordre, sans que ceux déjà affichés bougent sous le doigt :

1. **Actions** : toutes celles de l'interface (nouvelle note, carte, modèle,
   ouvrir les réglages à telle rubrique, tout voir, thème, arrêt d'urgence…).
   Une action a un nom, des mots pour la trouver, son raccourci s'il existe, et
   une condition ; celle qui n'a pas de sens ici ne se montre pas. Une action
   irréversible demande la même confirmation qu'ailleurs.
2. **Aller à** : canevas, cartes, documents, signets, cadres, projets, par leur nom.
3. **Dans le contenu** : la recherche de [connaissances.md](connaissances.md)
   (cartes, documents, fil, fichiers, mémoire), avec son extrait. Éteinte, une
   ligne le dit et mène au réglage.

Flèches et Entrée, Échap ou Ctrl+K ferme et rend le focus. Un début de mot
l'emporte sur un milieu, le nom sur les autres mots ; accents et casse ne
comptent pas ; à égalité, ce qui sert souvent remonte (retenu dans ce navigateur
seulement, moitié moins après quatorze jours), sauf l'arrêt d'urgence, jamais en
tête sans qu'on l'ait écrit. `>` en tête : les actions seules, toutes. Sinon un
groupe montre six actions ou huit endroits : un mot de plus précise. Un bouton
« Chercher » l'ouvre aussi, en plein écran sur téléphone.

Une seule liste d'actions (`web/src/actions.ts`) sert à la palette et à la
fenêtre des raccourcis. L'écran qui sait faire une action l'offre (`offrir`) tant
qu'il est là, avec sa condition ; sur téléphone, les actions du canevas sont
donc celles de la vue Canevas. Un nouvel endroit où aller s'ajoute dans
`lieuxDuProjet` (`web/src/palette.ts`).

Ctrl+K ne prend rien à un éditeur ou à une carte de Binome qui s'en sert, ni à
une carte HTML qui a le focus (c'est une autre page), et n'ouvre rien par-dessus
une fenêtre déjà ouverte.

### Changer un raccourci

Réglages, « Raccourcis clavier » (ou « Changer les raccourcis » dans la fenêtre
de la touche « ? ») : choisis un champ, presse les nouvelles touches. Elles
servent aussitôt partout : canevas, cartes, menus, palette, titres des boutons.
Sur un Mac, Cmd vaut Ctrl ; un chiffre se lit à sa place, quel que soit le clavier.

- **Se changent** : palette, aide, annuler et rétablir, tout choisir, dupliquer,
  grouper, supprimer, tout voir, zoomer sur le choix, 100 %. L'arrêt d'urgence,
  la voix et la capture gardent leur rubrique. Entrée, Échap, Tab, les flèches et
  copier-coller sont fixes.
- **Refusés** : une lettre ou un chiffre seul (il s'écrit), les touches fixes, et
  celles que le navigateur garde (Ctrl+T, N et W, avec ou sans Maj). D'autres,
  selon le navigateur ou le système, peuvent ne jamais arriver jusqu'à Binome.
- **Conflit** : les deux lignes le disent. En attendant, l'arrêt d'urgence, la
  voix et la capture passent d'abord, puis la première de la liste.
- **Revenir** : par ligne, ou « Tout remettre comme à l'origine ». Seuls les
  écarts sont retenus (`shortcuts` des réglages, communs à tous les appareils) ;
  changé, un raccourci perd aussi ses secondes touches (Ctrl+Y, Retour arrière).

## 2. Se repérer

- **Minicarte** : un bouton près du zoom la montre ; les éléments en petit, la
  vue en cadre ; cliquer ou glisser déplace la vue, au clavier aussi. Son état
  est retenu par navigateur. Absente sur téléphone et quand tout tient à l'écran.
- **Signets** : une vue nommée (canevas, place, zoom), partagée par le projet.
  « Garder cette vue » dans les options du canevas ; ils sont dans la barre
  latérale et la palette, se renomment et s'effacent.
  Document : table `signets` `{ id: { nom, canevas, x, y, w, h, ordre } }`
  (`web/src/signets.ts`) ; celui d'un canevas supprimé ne se montre pas.
- **Ranger** : le choix, un cadre ou tout le canevas ; en rangées, dans l'ordre
  de lecture, sans changer de taille ; ce qui est épinglé dans un cadre y reste.
  La vue s'amène sur ce qui vient d'être rangé.
  Calculé par le moteur (`binome_core::cadres::ranger`), annulé d'un seul geste :
  `POST /api/projects/{id}/ranger { cadre? | elements? | canevas? }` rend
  `{ elements, avant, apres }` (400 si c'est refusé, 403 si le projet est archivé
  ou en lecture seule).

## 3. Les cadres

Un élément `cadre` : un titre et un fond qui groupent des cartes. Un élément
appartient à un cadre par son champ `cadre` (jamais un cadre dans un cadre). Les
règles sont les mêmes dans `binome_core::cadres` et `web/src/cadres.ts`.

- « Grouper dans un cadre » (Ctrl+G) entoure le choix ; une carte lâchée
  dedans y entre, tirée dehors elle en sort, et on voit où elle va tomber. C'est
  son centre qui compte ; entre deux cadres qui se couvrent, elle reste dans le
  sien, sinon va dans celui de devant. Un cadre plié ne reçoit rien ainsi. Le
  fond d'un cadre laisse passer les gestes : il se tient par son en-tête.
- Déplacer le cadre déplace son contenu ; l'agrandir ne change pas les cartes ;
  « Ajuster au contenu » le serre autour. Les cadres restent derrière les cartes.
- Plié (`plie`), il ne montre que son titre et combien il contient ; ses cartes
  ne s'affichent plus mais restent vivantes pour le bus et les agents.
- Le supprimer rend ses cartes au canevas ; « Supprimer avec son contenu » est à part.
- Copié, il vient avec son contenu. Une carte copiée seule va dans le cadre où
  elle tombe.
- Dans un modèle de canevas ou de projet, un cadre garde ce qu'il contient, sauf
  les sous-canevas, rendus au canevas.
- Agents : `creer_cadre { titre, elements, canevas? }`,
  `modifier_cadre { id, titre?, plie?, ajouter?, retirer? }`, `ranger { cadre? |
  elements? | canevas? }` ; `lire_canevas` dit le cadre de chaque élément.
  `ajouter` agrandit le cadre pour tenir ce qui vient d'ailleurs, quitte à passer
  derrière un voisin. Mêmes droits d'écriture que `modifier_element`.

Les anciens documents se lisent tels quels ; un élément dont le cadre n'existe
plus est hors cadre.

## 4. Les liens et les agents

- Une carte choisie montre ses liens : un trait vers chaque carte du même
  canevas avec qui elle échange (même sujet du bus : l'une le publie, l'autre
  l'écoute, d'après leurs manifestes), le sujet écrit dessus. Un trait
  vers un cadre plié ou hors de la vue s'arrête à son bord ; vers un autre
  canevas, une pastille le nomme.
- « Montrer tous les liens » dans les options du canevas, retenu par navigateur.
  Un échange fait vivre son trait une seconde ; rien ne bouge si l'humain a
  demandé moins d'animations. 400 traits au plus, un avis compte les autres ;
  au-delà de 30, seuls ceux des cartes choisies gardent leur nom.
- Chaque agent qui travaille se voit là où il travaille : sur la carte qu'il
  écrit, sinon sur le portail du sous-canevas où il est (ou le cadre plié qui les
  cache). Il paraît à la première écriture de son tour et s'en va avec lui ; un
  onglet ouvert en cours de tour attend l'écriture suivante.

## 5. La ligne du temps

« Revoir » dans les options du canevas : une barre en bas, une marque par
modification du journal (qui, quoi, quand). La glisser montre le canevas tel
qu'il était, sans rien pouvoir y changer et sans lancer le code des cartes
(titre et texte seulement) ; ce qui apparaît, change ou part se voit et se dit.
Lecture à trois vitesses (Espace). « Plus ancien » remonte. « Reprendre ce
moment » remet le canevas affiché dans cet état, sous-canevas supprimés
compris : une écriture comme une autre, annulable. Un accès au réseau accordé
depuis ne revient pas en arrière, ni un accès retiré. Les autres continuent
pendant ce temps ; une ligne dit combien de changements sont arrivés. Échap
revient au présent, qui n'a pas cessé de vivre dessous. Projet archivé ou en
lecture seule : revoir oui, reprendre non.

Un cadre plié alors se revoit plié : son titre, pas ce qu'il contient. Seules les modifications qui ont touché ce canevas ont leur marque. Un moment
que l'historique ne sait plus rejouer se dit, et ne se propose plus.

API :

- `GET /api/projects/{id}/moments?canevas=&limite=&avant=&pair=` : `{ moments: [{ id,
  quand, auteurId, auteur, sorte, resume, elements }], avant, perdus }`, du plus
  ancien au plus récent ; 200 par page, 500 au plus. `avant` demande la page
  précédente (`null` : c'est tout) ; une page peut être vide et avoir une suite.
  `perdus` : il y en a eu d'autres, qui ne se rejouent plus. `pair` nomme le
  navigateur (son pair Loro) : `recus` dit alors combien de ses opérations le
  moteur a, et la page redemande tant qu'un geste est encore en route.
- `GET …/moments/{moment}?canevas=` : `{ canevas, elements: [{ id, genre, x, y, w,
  h, texte, cible, modele, marque }], reste }`. Jamais de code, d'état ni de
  secret ; 2 000 éléments et 4 000 caractères par texte au plus ; `marque` :
  `neuf`, `change`, `parti` ou `null` ; `canevas` nul : il n'existait pas. 404 :
  moment inconnu ; 409 : il ne se rejoue plus.
- `POST …/moments/{moment}/reprendre { canevas, nom }` : `{ elements, avant,
  apres }`. 403 : projet archivé ou en lecture seule ; 409 : rien à changer, ou
  ce canevas n'existait pas.

## 6. Le croquis

Un modèle livré `croquis`, vue faite par Binome comme la carte Fichier (clé
`croquis` du manifeste) : choisir, stylo, gomme, flèche, rectangle, texte, cinq
couleurs du thème, deux épaisseurs. Il se pose depuis « Modèle », ou par
`creer_carte { modele: "croquis" }`.

- La feuille fait toujours 1 200 × 800 unités, x vers la droite, y vers le bas ;
  la carte la montre entière ou de plus près. Chaque trait est une valeur de
  l'état de la carte (`trait:<id>`), donc partagé en temps réel, annulable trait
  par trait, et lisible par un agent : `{ forme, couleur, epaisseur, ordre,
  auteur, … }`, puis `points` (stylo : `x,y` ou `x,y,pression`, séparés par des
  espaces), `x, y, x2, y2` (ligne, flèche), `x, y, largeur, hauteur` (rectangle,
  ellipse) ou `x, y, texte`. Ce qui n'est pas une forme s'ignore ; un texte n'est
  jamais que du texte.
- Un trait garde au plus 2 000 points, simplifiés, et ne s'écrit qu'à la fin du
  geste ; une feuille, 5 000 traits ; un texte, 500 caractères.
- Le doigt dessine ; deux doigts déplacent et zooment la feuille ; le stylet donne
  sa pression et passe avant la paume. Sur un écran tactile, une carte du canevas
  se choisit d'abord d'un appui.
- « Envoyer » (à l'agent) joint l'image du croquis (fond compris) et ses formes en
  mots, textes compris ; un agent qui ne lit pas les images reçoit les mots seuls.
  Le moteur les écrit : `GET /api/projects/{id}/cartes/{carte}/croquis` rend
  `{ texte }`, ce que `lire_carte` donne aussi à la place de l'état. Au-delà de 200
  formes, seuls les textes des suivantes sont dits.
- Un agent dessine avec `dessiner_croquis { carte, traits, effacer? }` : des
  formes simples (ligne, flèche, rectangle, ellipse, texte) en coordonnées de la
  feuille, vérifiées, 500 au plus par appel ; si l'une est refusée, rien n'est
  dessiné. `effacer: true` retire ce que cet agent a dessiné, jamais les traits de
  l'humain ; une liste d'ids retire ces formes-là.
- Une image du projet peut servir de fond (réglage « Image de fond »), pour
  l'annoter : elle tient entière dans la feuille, qui prend alors l'encre du thème
  Papier dans les deux thèmes, lisible sur une image claire.
- Au clavier, sur la feuille : C, S, G, F, R, T prennent un outil ; N et Maj+N
  choisissent la forme suivante ou précédente ; les flèches la déplacent, Maj+flèches
  l'étirent, Suppr l'efface ; Entrée modifie le texte choisi, ou pose au milieu la
  forme de l'outil (une ligne, pour le stylo) ; Échap ne choisit plus rien ; +, −, 0
  zooment. Ce qui se passe est dit aux lecteurs d'écran.

## 7. Accessibilité

Tout ce qui se fait à la souris ici se fait au clavier, avec un nom pour les
lecteurs d'écran et un focus visible. Dans le canevas, Tab passe d'un élément à
l'autre dans l'ordre de lecture, cadre par cadre, et l'amène dans la vue ; Entrée
y entre (ou ouvre le sous-canevas), Échap en ressort ; au bout, le focus quitte le
canevas (`web/src/parcours.ts`). Les deux thèmes gardent
un contraste de 4,5:1 pour le texte.

## Livraison

18a : § 1 et § 5. 18b : § 2, 3 et 4. 18c : § 6. Le § 7 vaut pour les trois.

## Tests

Unitaires : classement de la palette, rangement, appartenance aux cadres,
traits simplifiés, moments. Intégration : outils, routes, droits, projet archivé.
Navigateur, deux thèmes et téléphone : aller à une carte d'un autre canevas par
Ctrl+K ; grouper, plier, déplacer, annuler ; revoir et reprendre un moment ;
dessiner à deux onglets et envoyer à un agent.
