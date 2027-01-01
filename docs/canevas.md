# Canevas éditable par les agents

Suite de `docs/conversation.md` (PR 5 et 6) : les agents lisent et modifient le
canevas du projet par des outils MCP simples, et la consigne leur explique
comment faire.

## 1. Outils MCP du canevas

Rappel du schéma (`crates/binome-core/src/schema.rs`) : `canvases` (id →
`{ name, parent }`, le canevas principal a l'id `root`), `elements` (id →
`{ canvas, kind, x, y, w, h, text, target? }`, `kind` = `note`, `portal` ou
`carte` — une carte HTML/JS, avec ses champs et ses outils décrits dans
[cartes.md](cartes.md)).
Coordonnées en pixels, x vers la droite, y vers le bas.

Toute modification passe par `Room::edit` au nom de l'agent (acteur
`kind: agent`, id et nom de l'agent) : elle est journalisée, diffusée en direct
à tous les onglets et attribuée. Le résumé du journal est une courte phrase
(« note ajoutée », « élément modifié », « élément supprimé », « sous-canevas
créé »). Les écritures sont directes : l'humain les voit et les annule.

**Désigner un canevas** (`canevas`, `parent`) : son id, ou son nom (insensible
à la casse, espaces de bord ignorés) ; `root`, `principal` et « Canevas
principal » désignent le canevas principal. Absent : le canevas principal.
Introuvable → erreur « Canevas introuvable : « X ». Utilise lister_canevas pour
voir les canevas. ». **Désigner un élément** (`id`) : son id exact. Introuvable →
« Élément introuvable : « X ». Utilise lire_canevas pour voir les ids. ».

Outils (en plus des cinq de la PR 6), descriptions en français :

- `lister_canevas {}` : l'arbre des canevas, une ligne par canevas, indentée
  de deux espaces par niveau, enfants triés par nom :
  `- Canevas principal (id root) : 3 éléments`
  `  - Détails (id k3…) : 1 élément` (« 0 élément », « 1 élément », « n éléments »).
- `lire_canevas { canevas? }` : première ligne `Canevas « {nom} » (id {id})`,
  puis `, dans « {nom du parent} »` si ce n'est pas le principal ; puis une ligne
  par élément, triés par y puis x :
  - note : `- note {id} en ({x}, {y}), {w}×{h} : {texte}` (texte sur une
    seule ligne : retours à la ligne remplacés par ` / `) ;
  - portail : `- portail {id} en ({x}, {y}), {w}×{h} → sous-canevas « {nom} » (id {target})` ;
  - carte : `- carte {id} en ({x}, {y}), {w}×{h} : {titre}` (son code se lit
    avec `lire_carte`) ;
  - cadre : `- cadre {id} en ({x}, {y}), {w}×{h}, {n} éléments : {titre}`, avec
    `, plié` après le compte s'il l'est.
  Ce qui est dans un cadre le dit après sa taille : `, dans le cadre {id}`.
  Sans élément : `(canevas vide)`. Les nombres sont arrondis à l'entier.
- `ajouter_note { texte, canevas?, x?, y?, largeur?, hauteur? }` : crée une
  note (220×140 par défaut). Si `x` **ou** `y` manque, la note prend la première
  place libre dans l'ordre de lecture, à 40 px au moins de tout élément, par
  rangées de 1600 px ; canevas vide → (0, 0). Un `x` ou un `y` donné seul est
  gardé. Réponse : `Note {id} ajoutée sur « {nom du canevas} » en ({x}, {y}).`,
  suivie, si elle en touche d'autres, de `Attention : il recouvre … Déplace-le
  avec modifier_element.` (trois éléments nommés au plus). Tout outil qui pose
  un élément suit la même règle et finit de la même façon.
- `modifier_element { id, texte?, x?, y?, largeur?, hauteur? }` : remplace le
  texte (le titre pour un portail), déplace, redimensionne. Aucun champ →
  erreur « Rien à modifier : donne texte, x, y, largeur ou hauteur. ». Largeur ou
  hauteur < 20 → erreur. Réponse : `Élément {id} modifié.` ; déplacé ou
  redimensionné, `Élément {id} modifié : il est en ({x}, {y}), {w}×{h}.` et
  l'avertissement de recouvrement.
- `supprimer_element { id }` : supprime l'élément (un portail ne supprime pas
  son sous-canevas). Réponse : `Élément {id} supprimé.` La suppression attend
  l'accord de l'humain selon le mode d'approbation `delete` (demander à chaque
  fois par défaut, voir [securite.md](securite.md)).
- `creer_sous_canevas { nom, parent?, x?, y? }` : crée le sous-canevas et son
  portail (200×120) dans `parent` ; placement du portail comme une note.
  Réponse : `Sous-canevas « {nom} » créé (id {canevas}), portail {portail} sur « {nom du parent} » en ({x}, {y}).`

- `supprimer_canevas { canevas }` : supprime un sous-canevas vide et les portails
  qui y mènent, même s'il n'en a plus ; un canevas qui contient quelque chose, ou le
  principal, est refusé. Même accord que `supprimer_element`.
- `creer_cadre { titre, elements?, canevas? }`, `modifier_cadre { id, titre?,
  plie?, ajouter?, retirer? }`, `ranger { cadre? | elements? | canevas? }` : les
  cadres et le rangement ([reperes.md](reperes.md) § 2 et 3). 500 éléments au plus
  par appel ; un refus n'écrit rien.

Un élément posé ou déplacé dans un cadre y entre ; un cadre déplacé emporte son
contenu.

Les outils `observer_element`, `ne_plus_observer` et `lister_observations`
(observer un élément ou un canevas, et le bouton « Notifier l'agent ») sont
décrits dans [notifier.md](notifier.md).

Arguments numériques : nombres JSON (entiers ou décimaux) ; autre type →
erreur « Argument « x » invalide (nombre attendu). ».

Nouvelles opérations dans `binome_core::ops` : `set_element_text(doc, id,
text)` (remplace tout le texte), `resize_element(doc, id, w, h)`,
`canvas_name`, `canvas_parent`, `canvases(doc) -> Vec<(id, name, parent)>`,
`element_info(doc, id) -> ElementInfo { id, canvas, kind, x, y, w, h, text,
target }`.

## Consigne du premier tour

Après la phrase des outils MCP (seulement si l'agent a les outils), le moteur
ajoute : « Le projet a un canevas infini : le canevas principal (id root) et des
sous-canevas, reliés par des portails. Pour le lire : lister_canevas,
lire_canevas (ids, positions, textes). Pour le modifier : ajouter_note,
modifier_element, supprimer_element, creer_sous_canevas. Pour grouper des
éléments dans un cadre titré : creer_cadre, modifier_cadre ; pour les aligner :
ranger. Les positions sont en pixels (x vers la droite, y vers le bas) ; une
note fait 220×140 ; laisse environ 40 px entre deux éléments ; sans x ni y, un
élément prend la première place libre, sans rien recouvrir : c'est le plus sûr.
Tes modifications apparaissent en direct chez l'humain, qui peut les annuler. »,
suivie de la phrase des observations ([notifier.md](notifier.md), § 5). Ce que
la consigne dit des fils est décrit dans [fils.md](fils.md).

## Protocole WebSocket (ajout)

Moteur → clients : `{ type: "agents", agents: ProjectAgent[] }` : la liste
complète des agents du projet a changé sans que l'humain enregistre les réglages
(par exemple l'agent jetable d'un flux). Le client remplace `info.agents`.

Moteur → clients : `{ type: "ecriture", actor, summary, avant, apres }` : un
agent vient d'écrire dans le projet. `avant` et `apres` sont les versions du
document (listes de `{ peer, counter }`) : l'interface en tire les éléments
touchés et de quoi annuler ces seules écritures.

## Gestes du canevas (interface)

- **Poser** (`web/src/place.ts`) : note, sous-canevas, carte, modèle, fichier et
  copie prennent la place libre la plus proche du milieu de la vue, et la vue
  vient dessus s'ils dépassent. Un double-clic pose une note là où il tombe.
- **Choisir** : clic ; Maj+clic ajoute ou retire ; Maj+glisser choisit ce qu'un rectangle touche (un cadre, s'il le couvre en entier) ;
  Ctrl+A choisit tout ; Échap quitte le champ, puis la sélection. Un groupe se
  déplace d'un bloc.
- **Agir sur la sélection** : Suppr, Ctrl+D (dupliquer), Ctrl+C / X / V (aussi
  d'un projet à l'autre), flèches (20 px) ; le clic droit ajoute « Mettre
  devant » et « Mettre derrière » (`z` de l'élément).
- **Grouper, ranger** : Ctrl+G met le choix dans un cadre ; « Ranger » (clic
  droit) et « Tout ranger » (options du canevas) alignent en rangées
  ([reperes.md](reperes.md)).
- **Au clavier** : Tab va d'un élément à l'autre, Entrée y entre, Échap en ressort.
- **Vue** : deux doigts sur le touchpad la déplacent, pincer zoome vers le
  pointeur, la molette de la souris zoome, le fond ou le bouton du milieu glissé
  la déplace, Ctrl+0 (100 %), Maj+1 (tout voir). Le navigateur ne dit pas si un
  défilement vient d'une molette ou d'un touchpad : Binome le devine au début de
  chaque geste (`web/src/molette.ts`) ; s'il se trompe, « Défilement sur le
  canevas » (Réglages, « Appareils ») tranche. Un geste commencé sur un texte ou
  une liste qui défile les fait défiler sans pousser la vue. Au-dessus d'une
  carte, pincer zoome le canevas (jamais la page du navigateur) et deux doigts le
  déplacent quand la carte n'en fait rien ([cartes.md](cartes.md) § 4). Elle est gardée par navigateur et par canevas (`web/src/vues.ts`).
  Un canevas jamais ouvert dans ce navigateur se montre à 100 % si tout y tient,
  sinon en entier. Quand le navigateur défile pour montrer le curseur d'une carte
  à moitié cachée, la caméra prend ce décalage. Si
  rien n'est visible, un avis propose « Tout voir ».
- **Annuler** (`web/src/annulation.ts`) : Ctrl+Z, Ctrl+Maj+Z ou Ctrl+Y, ses
  propres gestes seulement, chacun son étape ; un glissement en est une, la frappe
  d'un même texte aussi (moins de 800 ms entre deux touches) ; ce que le moteur
  pose à la demande de l'humain (modèle, fichier déposé) compte comme son geste.
  Dans un champ ou devant une fenêtre, ces touches n'agissent pas sur le projet ;
  dans une carte, hors d'un champ, si. Les boutons sont grisés quand il n'y a rien
  à faire.
- **Supprimer depuis la barre latérale** un sous-canevas ou une section qui
  contient quelque chose demande confirmation, avec ce qui partirait.
- **Avis en haut du canevas** : une suppression s'annule sur place ; les écritures
  d'un agent se suivent dans une ligne avec « Voir » (choisit ce qu'il a touché et
  y amène la vue) et « Annuler » (ses écritures de cette ligne, rien d'autre).

## Faux harness (ajouts)

`outil:json <nom_outil> <arguments JSON…>` : appelle n'importe quel outil avec
ces arguments (le premier objet JSON après le nom ; une mention `@Nom` peut
suivre) ; réponse `Outil : {texte du résultat}` comme les autres. Pratique pour
tester les outils du canevas et des fils.

## Précisions d'implémentation (moteur)

Choix faits en écrivant le moteur, là où le texte ci-dessus laissait un
choix :

- `ServerMsg::Agents { agents }` transporte des `serde_json::Value` (les
  `ProjectAgent` sérialisés) : `ProjectAgent` vit dans `binome-store`, qui
  dépend de `binome-core`, donc le protocole ne peut pas le nommer.
- Quand l'humain enregistre les réglages du projet, le client a déjà la liste
  dans la réponse du PUT : rien n'est diffusé, mais un agent retiré en plein tour
  est arrêté tout de suite.
- Un canevas désigné par une chaîne vide ou blanche vaut « absent » (le
  canevas principal) ; si plusieurs canevas portent le même nom, celui dont
  l'id est le plus petit gagne ; les ids, les alias et les noms sont essayés
  dans cet ordre.
- `ajouter_note` refuse aussi une largeur ou une hauteur < 20, avec le même
  message que `modifier_element` : « La largeur et la hauteur doivent faire au
  moins 20 pixels. ».
- `creer_sous_canevas` refuse un nom vide ou blanc : « Le nom du sous-canevas
  est vide. » ; le nom est rogné.
- Un portail dont le sous-canevas n'existe plus est lu `→ sous-canevas
  introuvable`.
