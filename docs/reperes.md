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

## 2. Se repérer

- **Minicarte** : un bouton près du zoom la montre ; les éléments en petit, la
  vue en cadre ; cliquer ou glisser déplace la vue, au clavier aussi. Son état
  est retenu par navigateur. Absente sur téléphone et quand tout tient à l'écran.
- **Signets** : une vue nommée (canevas, place, zoom), partagée par le projet.
  « Garder cette vue » dans les options du canevas ; ils sont dans la barre
  latérale et la palette, se renomment et s'effacent.
  Document : table `signets` `{ id: { nom, canevas, x, y, w, h, ordre } }`.
- **Ranger** : le choix, un cadre ou tout le canevas ; en rangées, dans l'ordre
  de lecture, sans changer de taille ; ce qui est épinglé dans un cadre y reste.
  Calculé par le moteur (`binome_core::places`), annulé d'un seul geste.

## 3. Les cadres

Un élément `cadre` : un titre et un fond qui groupent des cartes. Un élément
appartient à un cadre par son champ `cadre` (jamais un cadre dans un cadre).

- « Grouper dans un cadre » (Ctrl+G) entoure le choix ; une carte lâchée
  dedans y entre, tirée dehors elle en sort, et on voit où elle va tomber.
- Déplacer le cadre déplace son contenu ; l'agrandir ne change pas les cartes ;
  « Ajuster » le serre autour de son contenu.
- Plié (`plie`), il ne montre que son titre et combien il contient ; ses cartes
  ne s'affichent plus mais restent vivantes pour le bus et les agents.
- L'effacer rend ses cartes au canevas ; « Effacer avec son contenu » est à part.
- Agents : `creer_cadre { titre, elements, canevas? }`,
  `modifier_cadre { id, titre?, plie?, ajouter?, retirer? }`, `ranger { cadre? |
  elements? | canevas? }` ; `lister_canevas` dit le cadre de chaque élément.
  Mêmes droits d'écriture que `deplacer_element`.

Les anciens documents se lisent tels quels ; un élément dont le cadre n'existe
plus est hors cadre.

## 4. Les liens et les agents

- Une carte choisie montre ses liens : un trait vers chaque carte du même
  canevas avec qui elle échange (même sujet du bus), le sujet écrit dessus. Un trait
  vers un cadre plié ou hors de la vue s'arrête à son bord ; vers un autre
  canevas, une pastille le nomme.
- « Montrer tous les liens » dans les options du canevas, retenu par navigateur.
  Un échange fait vivre son trait une seconde ; rien ne bouge si l'humain a
  demandé moins d'animations.
- Chaque agent qui travaille se voit là où il travaille : sur la carte qu'il
  écrit, sinon sur le portail du sous-canevas où il est.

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

Seules les modifications qui ont touché ce canevas ont leur marque. Un moment
que l'historique ne sait plus rejouer se dit, et ne se propose plus.

API :

- `GET /api/projects/{id}/moments?canevas=&limite=&avant=` : `{ moments: [{ id,
  quand, auteurId, auteur, sorte, resume, elements }], avant, perdus }`, du plus
  ancien au plus récent ; 200 par page, 500 au plus. `avant` demande la page
  précédente (`null` : c'est tout) ; une page peut être vide et avoir une suite.
  `perdus` : il y en a eu d'autres, qui ne se rejouent plus.
- `GET …/moments/{moment}?canevas=` : `{ canevas, elements: [{ id, genre, x, y, w,
  h, texte, cible, modele, marque }], reste }`. Jamais de code, d'état ni de
  secret ; 2 000 éléments et 4 000 caractères par texte au plus ; `marque` :
  `neuf`, `change`, `parti` ou `null` ; `canevas` nul : il n'existait pas. 404 :
  moment inconnu ; 409 : il ne se rejoue plus.
- `POST …/moments/{moment}/reprendre { canevas, nom }` : `{ elements, avant,
  apres }`. 403 : projet archivé ou en lecture seule ; 409 : rien à changer, ou
  ce canevas n'existait pas.

## 6. Le croquis

Un modèle livré `croquis`, vue faite par Binome comme la carte Fichier : stylo,
gomme, flèche, rectangle, texte, cinq couleurs du thème, deux épaisseurs. Chaque
trait est une valeur de l'état de la carte (`trait:<id>`), donc partagé en temps réel,
annulable trait par trait, et lisible par un agent.

- « Envoyer à l'agent » joint l'image du croquis (fond compris) et la liste de
  ses textes ; un agent qui ne lit pas les images reçoit les formes en mots.
- Un agent dessine avec `dessiner_croquis { carte, traits, effacer? }` : des
  formes simples (ligne, flèche, rectangle, ellipse, texte) en coordonnées de la
  feuille, vérifiées, 500 au plus par appel.
- Une image du projet peut servir de fond, pour l'annoter.
- Un trait garde au plus 2 000 points, simplifiés ; une feuille, 5 000 traits.

## 7. Accessibilité

Tout ce qui se fait à la souris ici se fait au clavier, avec un nom pour les
lecteurs d'écran et un focus visible. Dans le canevas, Tab passe d'un élément à
l'autre dans l'ordre de lecture, cadre par cadre. Les deux thèmes gardent
un contraste de 4,5:1 pour le texte.

## Livraison

18a : § 1 et § 5. 18b : § 2, 3 et 4. 18c : § 6. Le § 7 vaut pour les trois.

## Tests

Unitaires : classement de la palette, rangement, appartenance aux cadres,
traits simplifiés, moments. Intégration : outils, routes, droits, projet archivé.
Navigateur, deux thèmes et téléphone : aller à une carte d'un autre canevas par
Ctrl+K ; grouper, plier, déplacer, annuler ; revoir et reprendre un moment ;
dessiner à deux onglets et envoyer à un agent.
