# Notifier l'agent des changements, observer un élément (chantier 3)

Deux façons de faire réagir un agent à ce que l'humain change dans le
canevas :

1. **à la main** : le bouton « Notifier l'agent » de la barre du canevas
   envoie à un agent ce que l'humain a changé depuis la dernière
   notification **de cet agent** (question tranchée n° 1) ;
2. **toute seule** : un agent demande à **observer** un élément ou un
   canevas ; quand l'humain a fini de le modifier, Binome prévient l'agent, ou
   crée un sous-agent avec une mission.

Tout le calcul est en Rust, dans le moteur (`binome-core::changes`) ;
l'interface n'affiche que le compteur, le menu et les marques.

## 1. Les changements de l'humain

### Qui a changé quoi

Chaque modification d'un agent ou du système passe par `Room::edit`, donc par
le document Loro **du moteur** ; celles de l'humain arrivent de son navigateur
(`Room::apply_remote`), qui a son propre pair Loro. Un changement est donc
**de l'humain** quand il vient d'un pair qui n'est pas le moteur.

Le moteur change de pair Loro à chaque ouverture du projet : chaque pair qu'il
a eu est retenu dans la table `engine_peers` du `journal.sqlite` du projet
(écrit en texte : 64 bits ne tiennent pas dans un entier SQLite signé). Un
pair inconnu est un navigateur, c'est-à-dire l'humain (une annulation par
l'humain d'un changement d'agent compte donc comme un changement de l'humain).

### Le calcul (`changes::human_changes`)

À partir d'un point de l'historique (des frontières Loro) :

- on parcourt, pour chaque pair qui n'est pas le moteur, ses opérations
  depuis ce point (`export_json_in_id_span`) et on relève les éléments
  touchés : posé dans `elements`, retiré de `elements`, ou un champ écrit
  (`x`, `y`, `w`, `h`, `canvas`, `text`…, via `get_path_to_container`) ;
- on compare chaque élément touché entre le document au point (`fork_at`) et
  le document actuel :

| Avant | Après | Résultat |
| --- | --- | --- |
| absent | présent | **ajouté** (que l'humain l'ait posé, ou qu'il ait modifié une note posée par un agent depuis le point) |
| présent | absent | **supprimé**, seulement si c'est l'humain qui l'a retiré |
| présent | présent | **modifié** : déplacé, redimensionné, changé de canevas, mis dans un cadre ou sorti du sien, ou texte modifié, seulement pour les champs que l'humain a écrits **et** qui ont changé |
| absent | absent | rien (ajouté puis supprimé entre-temps) |

Un élément remis comme il était (déplacé puis replacé) n'est pas un
changement ; ce qu'un agent a fait, même sur une note que l'humain a touchée,
n'est pas rapporté.

### Le texte (`changes::describe`)

Groupé par canevas (le principal d'abord, puis par nom), dans l'ordre de
lecture (y, puis x, puis id), une ligne par élément :

```
Canevas « Canevas principal » (id root) :
- note 3fa1c2 supprimée : « à supprimer »
- note 9b0e77 : déplacée de (300, 0) à (320, 40), redimensionnée de 220×140 à 300×200
- note a1b2c3 : texte modifié
  avant : « abc »
  après : « abcd »
- portail c4d5e6 : venu du canevas « Détails », titre modifié
  avant : « Détails »
  après : « Plus de détails »
- note c7d8e9 : mise dans le cadre f1a2b3
- note 0d9e8f ajoutée en (10, 500), 220×140 : « neuve »
```

Les textes cités sont sur une ligne (retours à la ligne en ` / `) et tronqués à
500 caractères (`…`) : l'agent relit le détail avec `lire_canevas`. Les
nombres sont arrondis à l'entier ; « note » est au féminin, « portail » et
« cadre » au masculin. Un cadre supprimé rend son contenu : seule sa suppression
compte.

## 2. Le bouton « Notifier l'agent »

Dans la barre du canevas : le bouton, un compteur et, à plusieurs agents, le choix de l'agent.

- **Le point de chaque agent** : la table `notify_points` du journal garde,
  sous la clé `agent:<id>`, les frontières Loro de sa dernière notification.
  Un agent qui n'en a pas encore reçoit pour point « maintenant » la première
  fois que le moteur compte ses changements (à l'ouverture d'un onglet) : ce
  qui précède ne lui est jamais envoyé. Un point que le document ne connaît
  pas (instantané plus ancien que le journal après un arrêt brutal) est
  remplacé de même.
- **Le compteur** : le nombre d'éléments changés depuis le point de l'agent
  choisi (pour `@tous`, l'agent le plus en retard). Le moteur envoie
  `{ type: "pending", counts: { <agentId>: n } }` à la connexion (après
  `history`), après chaque modification du document une fois le calme revenu
  (300 ms), et après chaque notification. À zéro, le bouton est désactivé.
- **Le menu** : l'agent par défaut (le premier du projet, « (par défaut) »),
  les autres agents, et `@tous` (s'il y a au moins deux agents).
- **L'envoi** : `{ type: "notify" }` (agent par défaut), `{ type: "notify",
  agentId }` ou `{ type: "notify", all: true }`. Pour chaque agent visé qui a
  des changements en attente, le moteur publie dans le fil, **au nom de
  l'humain**, puis remet à cet agent seulement (les mentions du texte ne
  sont pas lues : une note qui cite « @tous » ne réveille personne) :

  ```
  @Assistant Changements du canevas depuis ta dernière notification :

  Canevas « Canevas principal » (id root) :
  - note a1b2c3 : texte modifié
    avant : « Idée »
    après : « Idée retenue »

  Relis le canevas avec lire_canevas pour le détail.
  ```

  Avec `@tous`, chaque agent reçoit son propre message (chacun a son point).
  Le point avance une fois le message publié ; un agent sans changement ne
  reçoit rien. C'est un message de l'humain : il relance la conversation
  après un arrêt d'urgence et remet le garde-fou des échanges à zéro. Dans un
  projet archivé, rien n'est remis (le rappel « projet archivé » est publié
  une fois, comme pour un message tapé).

## 3. Observer un élément

### Rangement

Les observations sont dans le document du projet (synchronisées, visibles de
tous les onglets) :

```text
observations : Map<id, Map { agent, agentName, element? | canvas?, action,
               instruction?, base?, delayMs? }>
```

`agent` est l'id de l'agent qui observe, `agentName` son nom au moment de la
demande (le nom actuel l'emporte à l'affichage). Le point de chaque
observation est dans `notify_points` sous `observation:<id>`, posé à sa
création ; il avance à chaque déclenchement. Il est indépendant de celui du
bouton : une observation qui s'est déclenchée laisse le compteur du bouton
tel quel.

### Outils MCP (tous les agents qui ont les outils)

- `observer_element { id | canevas | sujet, action, consigne?, base?, delai? }` :
  - `id` (un élément, qui doit exister), `canevas` (id ou nom, comme
    `lire_canevas`) **ou** `sujet` (un sujet du bus des cartes,
    [cartes.md](cartes.md) § 12, publié ou non) ; aucun, ou plusieurs → « Donne
    id (un élément), canevas ou sujet : un seul des trois. » ;
  - `action` : `notifier` (un message à l'agent qui observe) ou `sous_agent`
    (Binome crée un sous-agent copie de `base`) ; autre → « Action inconnue :
    « X ». Choisis notifier ou sous_agent. » ;
  - `base` (avec `sous_agent`) : un agent dupliquable ; mêmes règles et mêmes
    erreurs que `creer_sous_agent` (rôle de l'appelant, base inconnue, pas
    dupliquable) ; absente → « Donne base : le nom d'un agent dupliquable
    (voir lister_agents). » ;
  - `delai` : secondes de calme, de 0,1 à 3600 ; absent : le réglage
    `observationDelay` (§ 4) ;
  - `consigne` : jointe au message, ou mission du sous-agent ;
  - observer à nouveau la même chose (même agent, même élément ou canevas)
    met l'observation à jour, sans changer son id ni son point ;
  - réponse : `Tu observes la note {id} (observation {oid}) : tu recevras un
    message quand l'humain aura fini ses modifications (délai : 0,4 s).` ;
    avec `sous_agent` : `… : un sous-agent copie de « {base} » sera créé quand
    l'humain aura fini ses modifications (délai : réglage, 1 s).`
- `ne_plus_observer { id }` : l'id de l'observation, ou celui de l'élément ou
  du canevas que l'appelant observe. On ne retire que les siennes (« L'observation
  {oid} est celle de {nom} : tu ne peux retirer que les tiennes. ») ;
  introuvable → « Observation introuvable : « X ». Utilise
  lister_observations pour voir les tiennes. ». Réponse : `Observation {oid}
  retirée.`
- `lister_observations {}` : une ligne par observation du projet, triées
  par id : `- {oid} : la note {id} « {texte court} », par {nom} (toi) →
  notifier, délai 0,4 s, consigne : « … »` (`sous-agent copie de « B »` pour
  l'autre action ; `délai réglage, 1 s` sans délai propre). Aucune :
  `(aucune observation)`.

`observer_element` et `ne_plus_observer` écrivent : dans un projet archivé,
ils répondent l'erreur des outils d'écriture.

### Déclenchement

- `Room::apply_remote` (une modification de l'humain) relève les éléments
  touchés par l'humain dans la mise à jour (`changes::touched`). Une
  observation se **réarme** si son élément est touché, ou, pour un canevas, si
  un élément touché y est (un élément supprimé ou qui change de canevas
  réarme toutes les observations de canevas : le calcul du déclenchement
  tranche).
- Un minuteur par observation (`calme.rs`) attend le délai **sans nouvelle
  modification** : chaque frappe le repousse, un texte en cours de frappe ne
  déclenche donc rien. L'échéance est comptée depuis la modification.
- Au déclenchement, on calcule les changements de l'humain depuis le point
  de l'observation, réduits à son élément (ou aux éléments qui sont, ou
  étaient, sur son canevas). Rien → le point avance, rien ne part.
- **Garde-fous** : pas plus d'un déclenchement en cours par observation : si
  l'agent qui observe (`notifier`) travaille encore, ou si le dernier
  sous-agent envoyé par l'observation (`sous_agent`) travaille encore,
  l'observation attend un nouveau délai. Un projet archivé ou arrêté
  d'urgence ne déclenche rien (le point ne bouge pas : les changements
  partiront au prochain déclenchement). Une observation retirée (par l'agent
  ou par l'humain) ne déclenche plus rien, pas plus que celle d'un agent qui a
  quitté le projet (elle reste visible : l'humain peut la retirer).
- `notifier` : un message de **Binome** dans le fil, remis à l'agent qui
  observe seulement :

  ```
  @Assistant Observation 4c2d1e : l'humain a fini de modifier la note a1b2c3.

  Canevas « Canevas principal » (id root) :
  - note a1b2c3 : texte modifié
    avant : « Brouillon »
    après : « Brouillon relu »

  Consigne : Corrige les fautes.

  Relis le canevas avec lire_canevas pour le détail.
  ```

  (ce que l'observation regarde : « la note X », « le portail X », « le
  canevas « Nom » (id X) », ou « l'élément X » s'il n'existe plus).
- `sous_agent` : Binome appelle `creer_sous_agent` au nom de l'agent qui
  observe (limite de sous-agents vivants, rôle et base vérifiés à nouveau),
  avec pour mission :

  ```
  {consigne, ou « Regarde ces changements de l'humain. »}

  L'humain a fini de modifier la note a1b2c3 (observation 4c2d1e de Assistant) :

  {changements}

  Rends compte à Assistant avec ecrire dans ce canal.
  ```

  La mission arrive dans le canal privé du créateur et du sous-agent (comme
  `creer_sous_agent`) : le sous-agent écrit à son créateur avec `ecrire`. Elle
  compte dans le garde-fou d'échanges entre agents. Un refus (limite atteinte…)
  est dit dans le fil : « L'observation {oid} de {nom} n'a pas pu créer de
  sous-agent : {erreur} ».

### Observer un sujet du bus des cartes

`observer_element { sujet, action, … }` : chaque publication du sujet (par
une carte ou un agent, quelle que soit sa portée) réarme le minuteur ;
l'observation se déclenche après le délai de calme, une rafale (un curseur
qu'on fait glisser) ne donne donc qu'un message. Son point est l'horodatage du
dernier événement envoyé (`notify_points`, 8 octets), posé à la création à
l'horloge du bus : ce qui a été publié avant n'est pas envoyé. Mêmes
garde-fous que pour un élément (un déclenchement à la fois, projet archivé ou
arrêté, agent parti). Réponse : `Tu observes le sujet « curseur » (observation
{oid}) : tu recevras un message quand il sera publié (délai : 0,3 s).` Le
message :

```
@Assistant Observation 4c2d1e : le sujet « curseur » a reçu 3 événements.

Le dernier, de carte « Curseur » (projet, horodatage 1766311200123) :
{"valeur":3}

Consigne : Recalcule.

Lis-les avec lire_evenements (sujet « curseur », depuis 1766311200000).
```

Avec `sous_agent`, la mission dit la même chose (« Regarde ces événements. »
sans consigne), suivie de « Rends compte à {nom} avec ecrire dans ce
canal. ». `lister_observations` écrit « le sujet « curseur » » ;
`ne_plus_observer` accepte aussi le nom du sujet. Une observation de sujet n'a
pas de marque sur le canevas.

### Interface

- Une marque discrète « observé par {nom} » (« (sous-agent) » pour l'autre
  action) au-dessus de l'élément observé, à droite ; « canevas observé par
  {nom} » dans la barre du canevas observé.
- Le petit × de la marque retire l'observation (une modification de l'humain
  dans le document) ; le moteur oublie son minuteur au prochain déclenchement.

## 4. Réglage

| Réglage (clé JSON) | Application (défaut) | Projet | Agent |
| --- | --- | --- | --- |
| Délai des observations (`observationDelay`, ms) | 1000 | oui | oui |

De 100 ms à une heure (refusé en 400 sinon). Héritage à trois niveaux comme
les autres réglages ([securite.md](securite.md)) : celui de l'agent qui
observe s'applique ; le `delai` donné à `observer_element` l'emporte.

## 5. Consigne des agents

Après la phrase du canevas : « Pour réagir à ce que l'humain change :
observer_element (un élément ou un canevas : tu reçois un message quand il a
fini de le modifier), ne_plus_observer, lister_observations. L'humain peut
aussi t'envoyer ses changements avec le bouton « Notifier l'agent » : tu
reçois ce qu'il a ajouté, supprimé, déplacé ou modifié depuis ta dernière
notification. » Un agent ordinaire qui peut créer des sous-agents lit en plus,
à la fin de sa phrase des sous-agents : « ; observer_element avec l'action
sous_agent en envoie un quand l'humain a fini de modifier ce que tu
observes. »

## Tests

| Niveau | Ce qui est vérifié |
| --- | --- |
| Unitaires (`binome-core`, `changes`) | la différence sur un historique connu (humain et agent en même temps), ajout puis suppression, remise en place, suppression par l'agent, texte et position, canevas, portail, troncature, version inconnue, champs touchés |
| Unitaires (`binome-core`, `observations`) | rangement, remplacement, retrait, entrées illisibles |
| Unitaires (`binome-store`) | pairs du moteur et points dans le journal ; `observationDelay` à trois niveaux et ses bornes |
| Unitaires (`binome-server`, `calme`) | minuteur avec horloge simulée (`tokio::time::pause`) : réarmement, une seule fois, clés indépendantes, annulation |
| Intégration (`tests/chat/bus.rs`) | observation d'un sujet : une rafale, un message, la liste, le retrait par le sujet, un sous-agent |
| Intégration (`tests/chat/notifier.rs`) | bouton → message (agent par défaut, un autre, `@tous`, rien en attente), point gardé après réouverture, observation → notification après la frappe, observation de canevas avec le réglage, observation → sous-agent et limite, humain qui retire, arguments, deux observations et leurs points, sous-agent occupé, bouton après un arrêt et dans un projet archivé, agent parti, projet archivé et arrêt d'urgence |
| Front (`notifier.ts`, `chat.ts`, `schema.ts`, `settings.ts`, `heritage.ts`) | menu, compteur, message, marques, retrait, réglage |
| Navigateur (`e2e/notifier.spec.ts`) | l'agent observe une note, l'humain la modifie, la notification arrive ; le bouton envoie le reste ; l'humain retire l'observation |

## Ce qui reste

- Les documents (sections, textes) ne sont pas suivis : seulement le canevas.
- Une observation dont l'élément est supprimé reste (elle se déclenche une
  fois, « supprimé », puis ne voit plus rien) ; l'agent ou l'humain la retire.
- Le compteur se recalcule en entier à chaque calme : pour un très long
  historique sans notification, le calcul grandit avec lui.
