# Cartes HTML/JS interactives (chantier 4a), bus d'événements (4b), fichiers liés et plein écran (4c)

Un agent (ou l'humain) construit des **cartes** : des éléments du canevas
écrits en HTML, CSS et JavaScript libres, qui forment un tableau de bord propre
au projet. La seule limite est la sécurité : une carte ne voit que ce que le
**pont** `binome` lui donne. Elle ne voit ni le jeton, ni l'API, ni le DOM de
l'application, et n'a pas le réseau sans l'accord de l'humain.

La partie 4a livre la carte isolée, son pont, ses droits, ses erreurs, son
historique et les outils des agents ; la partie 4b le bus d'événements
(`emettre`, `ecouter`, § 12), par lequel les cartes se parlent d'un canevas à
l'autre ; la partie 4c les fichiers liés, agrandir et plein écran, le
glisser-déposer et le collage (§ 14). Une carte lance aussi un flux de travail
([flux.md](flux.md) § 8).

## 1. Modèle

Un nouvel élément, `kind: "carte"`, dans `elements` (schéma dans
`crates/binome-core/src/schema.rs`, opérations dans `ops.rs`, règles des cartes
dans `cartes.rs`) :

| Champ | Type Loro | Rôle |
| --- | --- | --- |
| `text` | texte | le titre (comme une note) |
| `html`, `css`, `js` | textes | le code, coopératif comme tout texte |
| `rust` | texte, facultatif | son module Rust, compilé en WebAssembly ([rust.md](rust.md)) |
| `backend` | texte, facultatif | le programme de son back-end, dans un conteneur ([back-end.md](back-end.md)) |
| `manifeste` | valeur (objet JSON) | les droits que la carte demande (§ 6) |
| `etat` | carte Loro (clé → valeur JSON) | l'état partagé, synchronisé entre onglets et agents |
| `createur` | texte, facultatif | l'id de l'agent qui l'a créée (absent : l'humain) |
| `reseauAccorde` | liste, facultative | les origines que l'humain a accordées (§ 6) |
| `reseauRefuse` | liste, facultative | les origines qu'il a refusées : plus redemandées tant que le manifeste ne change pas |
| `fichiersConfies` | liste, facultative | les fichiers que l'humain a choisis pour elle dans ses réglages : elle les enregistre sans demander (§ 6) |
| `couleursPropres` | liste, facultative | les couleurs écrites en dur repérées (§ 9) ; absente s'il n'y en a pas |

Taille par défaut : 360×240. `lire_canevas` liste une carte comme les autres
éléments : `- carte {id} en (x, y), l×h : {titre}`.

Un canevas peut porter `cardNetwork` (`"ask"`, `"all"` ou `"none"`, absent :
hérité du canevas parent), voir § 6.

### Manifeste

```json
{
  "lit": ["id d'élément", "…"],
  "modifie": ["id d'élément", "…"],
  "reseau": ["https://api.exemple.fr", "…"],
  "bibliotheques": ["chart.js", "d3"],
  "publie": ["projet/curseur"],
  "ecoute": { "projet/brochage": { "type": "object", "required": ["broches"] } },
  "fichiers": ["meca/**/*.step", "/dossiers/Docs/*.md"],
  "fichiersEcrits": ["rapports/*.csv"],
  "crates": ["glam"]
}
```

Tout est facultatif ; `{}` (ou rien) : la carte ne lit ni ne modifie rien hors
d'elle-même et n'a pas le réseau. Le moteur vérifie et normalise
(`binome_core::cartes::Manifest::lire`) :

- `lit`, `modifie` : des ids (texte non vide), 100 au plus chacun ; `modifie`
  permet aussi de lire ;
- `reseau` : des origines `http://` ou `https://` (hôte, port facultatif, rien
  après : `https://Exemple.fr/chemin` s'écrit `https://exemple.fr`), ou `*`
  (tout) ; 20 au plus ; doublons retirés, ordre gardé ;
- `bibliotheques` : des noms de la liste du § 3 ;
- `publie`, `ecoute` : les sujets du bus que la carte publie et écoute (§ 12),
  une liste de sujets ou un objet sujet → type d'échange (`"valeur"`,
  `"table"`… voir [echanges.md](echanges.md) § 4) ou schéma JSON (`null` ou
  `true` : pas de schéma) ; 50 sujets au plus chacun ; un sujet fait de 1 à 200 caractères,
  sans espace ; un schéma est vérifié à l'écriture du manifeste (« manifeste.ecoute :
  le schéma de « x » est invalide : … »). Normalisé : une liste s'il n'y a aucun
  schéma, sinon un objet ;
- `tunnels` : les canaux d'octets de la carte, un objet nom → mode (`"complet"` ou
  `"direct"`), 20 au plus (voir [back-end.md](back-end.md) § 4) ;
- `fichiers`, `fichiersEcrits` : les motifs des fichiers que la carte lit, et
  ceux qu'elle écrit (écrire permet aussi de lire), 50 au plus chacun (§ 14) ;
  un motif est vérifié et normalisé à l'écriture du manifeste
  (`binome_core::fichiers::Motif`) ;
- `apercu` : le nom d'une recette du projet ; l'interface montre alors son
  application à la place du code de la carte (voir [apercu.md](apercu.md)) ;
- `navigateur` : `true` ; l'interface montre alors le navigateur des agents
  (voir [navigateur.md](navigateur.md)) ;
- `code` : `true` ; l'interface montre alors les fichiers du projet, leurs
  versions et Git (voir [code.md](code.md)) ;
- `fichier` : `true` ; l'interface montre alors le fichier du paramètre
  `chemin` (voir [fichier.md](fichier.md)) ;
- `image` : `true` ; l'interface montre alors l'image du paramètre `chemin`, à
  créer ou à retoucher (voir [images.md](images.md)) ;
- `connaissances` : `true` ; l'interface montre alors la recherche dans le
  projet et sa mémoire (voir [connaissances.md](connaissances.md)) ;
- `methodes` : `true` ; l'interface montre alors les méthodes du projet (voir
  [methodes.md](methodes.md)) ;
- `recherche` : `true` ; l'interface montre alors une recherche sur le web (voir
  [recherche.md](recherche.md)) ;
- `croquis` : `true` ; l'interface montre alors la feuille à dessiner (voir
  [reperes.md](reperes.md) § 6) ;
- `terminal` : `true` ; la carte est un terminal, que seul l'humain ouvre
  (voir [terminal.md](terminal.md)) ;
- `qualite` : `true` ; l'interface montre alors ce que valent les tests du
  projet (voir [qualite.md](qualite.md)) ;
- `memoire` : `true` ; la carte peut garder une note dans la mémoire du projet (§ 6) ;
- `flux` : les flux de travail que la carte peut lancer, par leur nom ;
  `editeurFlux` et `demandeFlux` : l'interface montre alors les flux du projet,
  ou une question d'un flux (voir [flux.md](flux.md)) ;
- `textes` : les textes de la carte dans d'autres langues, `{ "en": { "Ajouter":
  "Add" } }` ; 20 langues, 500 textes par langue et 128 Kio au plus ; une
  traduction garde les `{noms}` de son texte. `lire_carte` n'en montre que le
  compte, et `modifier_carte` les garde quand le nouveau manifeste n'en a pas
  (voir [langues.md](langues.md) § 5) ;
- une autre clé est refusée (« Clé inconnue dans le manifeste : « x ». Clés
  possibles : lit, modifie, reseau, bibliotheques, publie, ecoute, tunnels,
  fichiers, fichiersEcrits, apercu, navigateur, code, terminal, fichier, connaissances,
  qualite, equipe, tournoi, croquis, memoire, flux, editeurFlux, textes,
  backend. »), pour qu'une faute
  de frappe ne passe pas inaperçue.

## 2. Rendu et isolement

Une carte s'affiche dans une `iframe sandbox="allow-scripts allow-forms"`, **sans**
`allow-same-origin` (son origine est opaque), servie par une **seconde
origine** du moteur :

- port : celui du moteur + 1 (`--port-cartes`, `BINOME_PORT_CARTES`) ;
- nom : l'autre nom de la machine locale (`localhost` quand l'interface est
  ouverte sur `127.0.0.1`, et inversement). La carte est ainsi sur un autre
  **site** que l'interface : Chromium la fait tourner dans un autre processus,
  et une carte qui boucle ne fige pas l'interface (§ 4).

Les cartes partagent ce processus : une carte qui boucle les fige toutes. Au
premier gel à plusieurs, l'interface les recharge chacune sous un nom à elle
(`carte-<billet>-<n>.localhost`, donc un site et un processus par carte), sans
accuser personne ; celle qui se fige encore est la coupable, et repart sous un
nouveau nom quand on la recharge. Un processus par carte dès le départ
prendrait trop de mémoire. Un navigateur qui ne joint pas les noms
`*.localhost`, ou un autre appareil, garde le processus commun.

L'interface demande l'adresse d'une carte au moteur :
`GET /api/projects/{id}/cartes/{carte}/adresse?hote=<nom de la page>` →
`{ "adresse": "http://localhost:7071/c/<billet>", "reseau": { "sorte", "origines" } }`
(`sorte` : `aucun`, `demande`, `accorde`, `refuse`, `libre` ou `ferme`,
calculé par le moteur : l'en-tête de la carte le montre). Le billet est un jeton
aléatoire, le même pour une carte pendant toute la vie du moteur ; il ne donne
accès qu'à cette carte, et à rien d'autre. Le thème suit en paramètre
(`?theme=encre`, § 9). Sans seconde origine démarrée : 503.

L'origine des cartes ne sert que :

| Route | Contenu |
| --- | --- |
| `GET /c/{billet}` | la page de la carte, construite par le moteur à chaque chargement |
| `GET /pont.js` | le pont (`web/src/cartes/pont-carte.ts`, construit dans `web/dist`) |
| `GET /binome.css` et `GET /assets/*.woff2` | le thème et ses polices |
| `GET /bibliotheques/{nom}.js` | les bibliothèques locales (§ 3) |

Tout le reste répond 404 ; elle n'a ni API, ni WebSocket, ni jeton. Elle
n'accepte qu'un `Host` local (comme le moteur) ; l'en-tête `Origin` d'une
carte vaut `null` et n'est pas vérifié. Les fichiers statiques portent
`Access-Control-Allow-Origin: *` (une police se charge en CORS depuis une
origine opaque).

**La page** :

```html
<!doctype html>
<html lang="fr" data-theme="encre">  <!-- absent avec le thème Système -->
<head>
<meta charset="utf-8">
<link rel="stylesheet" href="/binome.css">
<script>window.__binome = { carte, titre, etat, theme, lignes };</script>
<script src="/pont.js"></script>
<script src="/bibliotheques/chart.js"></script>   <!-- une par bibliothèque du manifeste -->
<style>{css}</style>
</head>
<body>
{html}
<script>{js}</script>
</body>
</html>
```

`</script` dans le JavaScript et `</style` dans le CSS sont neutralisés
(`<\/script`), et l'objet initial est écrit sans `<` ; la page sait à quelle
ligne commence le JavaScript (`lignes`), pour que les erreurs donnent la ligne
du champ `js` et non celle de la page.

**En-têtes de la page** : `Cache-Control: no-store`,
`X-Content-Type-Options: nosniff`, `Referrer-Policy: no-referrer`, et la CSP
(`binome_core::cartes::csp`), où `O` est l'origine des cartes :

```
default-src 'none'; script-src 'unsafe-inline' 'unsafe-eval' O; style-src 'unsafe-inline' O;
font-src O; img-src O data: blob:{réseau}; media-src O/d/ data: blob:; connect-src O/d/ {réseau};
form-action 'none'; base-uri 'none'; frame-src 'none'; worker-src {'none', ou blob: avec occt}
```

Sans réseau (le défaut), `connect-src` ne mène qu'aux documents déposés dans le
projet, `O/d/` ([back-end.md](back-end.md) § 5) : `fetch`, `XMLHttpRequest`,
`WebSocket` et `EventSource` échouent partout ailleurs. Avec le réseau (§ 6), `connect-src` et
`img-src` reçoivent les origines accordées (`*` : toutes). Une carte dont le
manifeste a des fichiers (§ 14) reçoit aussi l'origine des cartes dans
`connect-src` et `media-src`, pour lire un gros fichier par son adresse : elle
n'y trouve que les fichiers statiques et ses propres fichiers (les pages et
les fichiers des autres cartes demandent un billet ou un jeton). Le JavaScript
inline est permis (et `submit` d'un formulaire arrive au code de la carte,
sans que rien parte : le pont le retient, et `form-action 'none'`) : c'est ce qu'est une carte, et elle est isolée par le
bac à sable et la CSP, pas par l'interdiction du script.

Une carte n'a pas d'ouvrier (Worker), sauf celle qui charge la bibliothèque
`occt` (§ 3) : trianguler une pièce de CAO figerait sa page. Elle en lance
alors depuis un `blob:`, et reçoit l'origine des cartes dans `connect-src` pour
charger OpenCascade. L'ouvrier hérite de la politique de la page : il ne sort pas
plus qu'elle (`e2e/cartes-3d.spec.ts` l'essaie).

**Sorties que la CSP ne couvre pas.** Bloquer `fetch` ne suffit pas à une
carte sans réseau ; deux autres chemins sont fermés, et le test navigateur les
essaie :

- *changer sa propre adresse* (`location.href = "https://…?secret"`) : la page
  de Binome est servie avec `Content-Security-Policy: frame-src O` (les deux
  noms locaux de l'origine des cartes, et ses noms `*.localhost`, ceux d'une
  carte figée et des aperçus, qu'un billet au hasard protège ; `'none'` si elle n'est pas démarrée),
  donc le navigateur refuse au cadre toute autre adresse ;
- *WebRTC* : la page de la carte porte `Connection-Allowlist:
  (response-origin "https://api.exemple.fr" …)`, avec les seules origines
  accordées (pas d'en-tête avec `*`). Chromium refuse alors toute autre
  connexion, WebRTC compris. Pour les navigateurs qui l'ignorent, le pont
  (`web/src/cartes/isolement.ts`) retire `RTCPeerConnection` avant le code de
  la carte, ainsi que les cadres imbriqués (`iframe`, `object`…), qui en
  apporteraient un neuf ; chaque cadre retiré est une erreur de la carte.

Avec cet en-tête, Chromium refuse aussi de suivre une redirection : une carte
qui a le réseau déclare l'adresse finale de son API.

**Rechargement.** L'interface recharge la carte quand son code (`html`, `css`,
`js`), son manifeste ou son droit au réseau changent, après 300 ms de calme. Un
changement de l'état ou du thème ne la recharge pas : le pont le lui passe.

## 3. Bibliothèques locales

Servies hors ligne par l'origine des cartes, copiées de `node_modules` dans
`web/dist/bibliotheques/` à la construction (`vite.config.ts`), versions
épinglées dans `web/package.json` :

| Nom | Fichier servi | Version | Licence |
| --- | --- | --- | --- |
| `chart.js` | `/bibliotheques/chart.js` (`chart.js/dist/chart.umd.min.js`, global `Chart`) | 4.6.3 | MIT |
| `d3` | `/bibliotheques/d3.js` (`d3/dist/d3.min.js`, global `d3`) | 7.9.2 | ISC |
| `mermaid` | `/bibliotheques/mermaid.js` (global `mermaid`) | 13.0.0 | MIT |
| `donnees` | `/bibliotheques/donnees.js` (`web/src/bibliotheques/donnees.ts`, global `Donnees`) | Binome | AGPL-3.0 |
| `apprendre` | `/bibliotheques/apprendre.js` (`web/src/bibliotheques/apprendre.ts`, global `Apprendre`) | Binome | AGPL-3.0 |
| `plan` | `/bibliotheques/plan.js` (`web/src/bibliotheques/plan/`, global `Plan`) | Binome | AGPL-3.0 |
| `trois` | `/bibliotheques/trois.js` (`web/src/bibliotheques/trois/`, global `Trois`, avec three.js 0.188.0) | Binome | AGPL-3.0 (three.js : MIT) |
| `occt` | `/bibliotheques/occt.js` (`web/src/bibliotheques/occt.ts`, global `Occt`), qui charge `occt-import-js` 0.0.23 (`.js` et `.wasm`) | Binome | AGPL-3.0 (`occt-import-js` et OpenCascade : LGPL-2.1, licences copiées à côté) |

Les cinq dernières sont à Binome, pour que chaque carte ne les réécrive pas :

- **`Donnees`** lit ce qui se montre en graphique ou en table. `deTexte(texte)`
  (CSV ou JSON) et `deBus(donnees, horodatage)` rendent `{ colonnes: [{ nom,
  sorte }], lignes }`, `sorte` valant `nombre`, `date` ou `texte` ; `tableDeFlux()` et
  `ajouterPoint(table, point, max)` gardent les derniers points d'un flux ;
  `graduations`, `dateCourte` et `ecrireNombre` écrivent les axes.
- **`Apprendre`** fait réviser et mesure une confiance ([apprentissage.md](apprentissage.md)).
  `reviser(avant, su, aujourdhui, intervalles)` rend la prochaine date d'une question
  (Leitner), `trier` et `bilan` ce qui attend ; `score`, `tranches`, `suivi` et
  `verdict` lisent une liste de `{ sur, juste }` (Brier) ; `jour`, `plusTard` et
  `dansCombien` comptent en jours ; `morceaux` sépare le code d'une phrase ;
  `garderFocus(zone, dessiner)` redessine sans faire perdre le clavier.
- **`Plan`** montre un dessin. `naviguer(element, { boite, dessiner, cliquer?,
  survoler?, kMax? })` donne le zoom et le déplacement (souris, molette, doigts, clavier) à
  n'importe quel dessin ; `lireDxf(texte)` rend une scène (couches, traits,
  textes, accroches), que `preparer(scene, choisis?)` dessine sur un canvas ;
  `accrocher`, `trouver` et `boite` y cherchent un point, un objet, un cadre.
  `lireKicad(texte)` rend `{ sorte, scene, composants, feuilles }` d'un
  schéma ou d'un circuit, et `nomenclature(composants)` une table.
- **`Trois`** donne three.js (`Trois.THREE`), `OrbitControls`, et de quoi montrer une
  pièce : `lire(chemin, octets, lireCao)` rend `{ objet, unite }`, z vers
  le haut ; `arbre`, `boite`, `placer` et `VUES`, `coupe`, `accrocher`.
- **`Occt`** : `lecteur()` rend le `lireCao` de `Trois.lire`, qui triangule un STEP, un
  IGES ou un BREP dans un ouvrier.

Une carte peut aussi écrire elle-même `<script src="/bibliotheques/d3.js">`.

## 4. Le pont `binome`

Pour écrire une carte dans son éditeur et l'essayer sans agent :
[sdk-cartes.md](sdk-cartes.md).

`/pont.js` est chargé avant tout le reste et définit `window.binome`. Il parle à
l'interface par `postMessage` ; chaque côté vérifie la source (`event.source`
est la fenêtre de la carte, ou son parent).

| Fonction | Rôle |
| --- | --- |
| `binome.carte` | `{ id, titre }` |
| `binome.etat.lire(clé?)` | l'état (une copie), ou la valeur d'une clé ; synchrone, disponible dès la première ligne |
| `binome.etat.ecrire(clé, valeur)` | écrit une clé (valeur JSON ; `undefined` ou `null` la retire) ; promesse |
| `binome.etat.surChangement(f)` | `f(état)` à chaque changement, d'où qu'il vienne (autre onglet, agent, la carte) ; rend de quoi se désabonner |
| `binome.parametres.lire(nom?)` | les paramètres du modèle de la carte, ou l'un d'eux ; elle se recharge quand ils changent ([modeles.md](modeles.md)) |
| `binome.langue`, `binome.region` | la langue de Binome (`fr`, `en`) et la région (`en-GB`) pour les nombres et les dates ; la même que `<html lang>` |
| `binome.texte(texte, valeurs?)` | le texte, traduit par `textes` du manifeste s'il y est, avec ses `{noms}` remplis |
| `binome.accord(n, un, plusieurs, valeurs?)` | le même, accordé avec `n`, que `{n}` écrit à la façon de la région |
| `binome.canevas.lire(id)` | `{ id, sorte, texte, x, y, largeur, hauteur }` (et `etat` pour une carte), si `id` est dans `lit` ou `modifie` |
| `binome.canevas.modifier(id, champs)` | `texte`, `x`, `y`, `largeur`, `hauteur` d'un élément de `modifie` ; suit l'approbation `card` (§ 6) |
| `binome.demander(question, agent?)` | un message à un agent (§ 7) |
| `binome.taille(largeur, hauteur)` | redimensionne la carte (120 à 4000 × 60 à 4000 pixels) |
| `binome.travail(enCours)` | `true` tant que la carte garde un travail pas enregistré : Binome ne la recharge plus seul (elle propose de le faire), et demande avant de quitter son canevas, le projet ou la page |
| `binome.reglages()` | ouvre les réglages de la carte : pour un bouton « Choisir un fichier » sur une carte vide |
| `binome.theme` | `{ nom, sombre, couleur(jeton), surChangement(f) }` (§ 9) |
| `binome.emettre(sujet, donnees?, portee?)` | publie sur le bus (§ 12) ; promesse de l'événement publié |
| `binome.ecouter(sujet, f)` | s'abonne : `f(donnees, evenement)`, d'abord avec la dernière valeur du sujet s'il y en a une, puis à chaque événement ; promesse d'une fonction qui désabonne |
| `binome.historique(sujet, n)` | les `n` derniers événements du sujet, le plus ancien d'abord |
| `binome.canal(sujet)` | une valeur partagée : `{ lire, ecrire, surChangement, fermer }` ([echanges.md](echanges.md) § 2) |
| `binome.appeler(sujet, donnees?, { portee, delai }?)`, `binome.repondre(sujet, f)` | une question à une autre carte et sa réponse ([echanges.md](echanges.md) § 3) |
| `binome.backend.appeler(nom, donnees?, { delai }?)` | une fonction du back-end de la carte et sa réponse ([back-end.md](back-end.md) § 3) |
| `binome.tunnel(nom)` | un canal d'octets de `tunnels` : `{ envoyer, surMessage, surOuverture, surFermeture, fermer }` ([back-end.md](back-end.md) § 4) |
| `binome.fichiers.lire(chemin)` | un texte, ou un `ArrayBuffer` pour un binaire, d'un fichier des motifs de `fichiers` (§ 14) |
| `binome.fichiers.url(chemin)` | l'adresse du fichier sur l'origine des cartes, pour `<img>`, `<video>` ou une bibliothèque |
| `binome.documents.deposer`, `.lire`, `.url` | un gros contenu à passer à une autre carte par sa référence ([back-end.md](back-end.md) § 5) |
| `binome.fichiers.lister(motif)` | `[{ chemin, taille }]`, triés, 1000 au plus |
| `binome.fichiers.surChangement(motif, f)` | `f([{ chemin, existe }])` quand des fichiers du motif changent sur le disque ; promesse d'une fonction qui désabonne |
| `binome.fichiers.ecrire(chemin, contenu)` | un texte ou des octets, si `fichiersEcrits` le permet et que le dossier est en écriture ; suit l'approbation `card` |
| `binome.flux.lancer(nom, entree?)` | lance un flux nommé dans `flux` ; promesse de son résultat, rejetée s'il échoue, refuse ou est arrêté ([flux.md](flux.md) § 8) |
| `binome.memoire.retenir({ titre, texte, id? })` | garde une note dans la mémoire du projet, ou corrige celle de cet `id` ; promesse de `{ id }` (§ 6) |

Les textes écrits dans `html`, et les attributs `title`, `aria-label` et
`placeholder`, passent par le même dictionnaire avant que `js` démarre.

Une promesse rejetée porte un message dans la langue de Binome (« La carte n'a pas le droit
de lire « x » : ajoute-le à manifeste.lit. »).

**Messages** (champ `binome: 1` partout) :

| Sens | Message |
| --- | --- |
| carte → interface | `{ n, op, args }` : appel (`op` : `etat.ecrire`, `canevas.lire`, `canevas.modifier`, `demander`, `memoire.retenir`, `flux.lancer`, `taille`, `reglages`, `bus.emettre`, `bus.ecouter`, `bus.historique`, `bus.appeler`, `bus.repondre`, `fichiers.lire`, `fichiers.url`, `fichiers.lister`, `fichiers.motif`, `fichiers.ecrire`, `documents.deposer`, `documents.url`) |
| interface → carte | `{ n, ok: true, valeur }` ou `{ n, ok: false, erreur }` : réponse |
| interface → carte | `{ evenement: "etat", etat }`, `{ evenement: "theme", theme }`, `{ evenement: "bus", bus }` (un événement du bus), `{ evenement: "fichiers", chemins }` (des fichiers changés) |
| carte → interface | `{ signal: "pret" }`, `{ signal: "battement" }`, `{ signal: "erreur", erreur }`, `{ signal: "garder", sujet, donnees, portee? }` (une valeur d'un canal qui attend son tour), `{ signal: "travail", enCours }` (un travail pas enregistré, ou plus), `{ signal: "echap" }` (Échap pressé dans la carte), `{ signal: "annuler" }` et `{ signal: "retablir" }` (Ctrl+Z, Ctrl+Maj+Z ou Ctrl+Y hors d'un champ), `{ signal: "molette", molette }` (un défilement ou un pincement que la carte n'a pas fait sien) |
| les deux | `{ tunnel, … }` : un tunnel, désigné par un nombre que la carte choisit. De la carte : `ouvrir` (un nom), `n` et `octets`, `lu`, `fermer`. De l'interface : `ouvert`, `octets`, `parti` ou `perdu` (le `n` d'un envoi), `refus` |

**Limites** (le pont de l'interface, `web/src/cartes/pont.ts`) : 50 appels par
seconde et par carte (au-delà : « Trop d'appels : 50 par seconde au plus. » ;
`bus.emettre`, `bus.appeler` et `bus.repondre` n'y comptent pas, le moteur les
limite lui-même, § 12),
une clé d'état de 1 à 200 caractères, une valeur de 64 Kio au plus une fois en
JSON.

**Molette et touchpad.** La page d'une carte garde un défilement qui fait
défiler un de ses éléments, ou dont son code a appelé `preventDefault()` (un
écouteur `wheel` non passif : un zoom à elle, par exemple). Le reste remonte au
canevas : deux doigts le déplacent, pincer le zoome ; la molette seule d'une
souris n'y fait rien, comme avant. Le code d'une carte peut envoyer ce message
lui-même : il ne peut que déplacer ou zoomer la vue.

**Qui écrit ?** `etat.ecrire` et `taille` sont des modifications de la carte
elle-même, faites par l'interface au nom de l'humain qui l'affiche (comme s'il
avait bougé la carte). `canevas.modifier`, `demander` et le bus passent par le moteur
(§ 6, 7 et 12), au nom de la carte (acteur système `carte:{id}`, nommé
« carte « titre » »).

**Chien de garde.** Le pont envoie un battement toutes les 500 ms. Sans
battement pendant 5 secondes (10 au premier chargement, trois fois plus pour la
carte d'un plugin, qui peut porter un logiciel entier) alors que la page est visible, l'interface **fige** la carte : son cadre est retiré (ce qui arrête
la boucle), la carte affiche « Carte figée : elle ne répondait plus. » et un
bouton « Recharger ». Le gel compte comme une erreur (§ 8).

## 5. Outils MCP

Descriptions en français ; erreurs en `isError: true`. Un projet archivé refuse
`creer_carte`, `modifier_carte` et `revenir_carte`.

- `creer_carte { modele, parametres?, … }` : une copie d'un modèle, voir
  [modeles.md](modeles.md) § 3.
- `creer_carte { titre, html, css?, js?, manifeste?, canevas?, x?, y?, largeur?, hauteur? }` :
  placement comme `ajouter_note` (première place libre sans x ni y), 360×240 par
  défaut, 20 pixels au moins. Réponse : `Carte {id} créée sur « {canevas} » en
  ({x}, {y}).`, suivie au besoin de la phrase des couleurs (§ 9) et de celle du
  réseau : ` Elle demande le réseau ({origines}) : l'humain doit l'accorder.`,
  ` Elle a le réseau : ce canevas le donne à toutes ses cartes.` ou ` Le réseau
  des cartes est fermé sur ce canevas : elle n'y aura pas accès.`
- `modifier_carte { id, remplacements?, titre?, manifeste?, etat? }` : au moins
  un champ (« Rien à modifier : donne remplacements, titre, manifeste ou
  etat. »). Pas de réécriture complète :
  - `remplacements: [{ champ?, avant, après }]` (`apres` sans accent est lu
    aussi) : appliqués dans l'ordre, chacun sur le texte laissé par le
    précédent. `champ` (`html`, `css` ou `js`) absent : les trois sont
    cherchés. `avant` doit y apparaître **exactement une fois** ; sinon
    erreur, et rien n'est appliqué : « Remplacement 2 : « avant » est
    introuvable dans html, css et js. », « Remplacement 1 : « avant »
    apparaît 3 fois dans js : donne un passage plus long. ». Seul cas d'un
    `avant` vide : un champ donné et vide, qu'on remplit ;
  - `manifeste` remplace le manifeste (vérifié) ; `titre` le titre ;
  - `etat` : un objet dont chaque clé est écrite (`null` la retire).

  Réponse : `Carte {id} modifiée.` puis, au besoin, les phrases des couleurs et
  du réseau. Les remplacements sont des éditions ciblées des textes Loro :
  l'humain qui modifie le même code en même temps ne perd rien.
- `lire_carte { id }` :

  ```
  Carte « Météo » ({id}) sur « Canevas principal » en (0, 0), 360×240, créée par Assistant.
  Manifeste : {"reseau":["https://api.exemple.fr"]}
  Réseau : demandé (https://api.exemple.fr)
  Erreurs : 2 (erreurs_carte pour le détail)
  Version : 3 (historique_carte pour les autres)
  État : {"ville":"Lyon"}
  --- html ---
  …
  --- css ---
  …
  --- js ---
  …
  ```

  `créée par l'humain` sans créateur ; `Version :` n'est écrit qu'avec
  l'historique ; la ligne des couleurs propres s'ajoute s'il y en a.
  `Réseau :` vaut `aucun` (rien demandé), `accordé (…)`, `demandé (…)`,
  `refusé (…)`, `libre sur ce canevas (…)` ou `fermé sur ce canevas`.
- `erreurs_carte { id }` : `Aucune erreur depuis la dernière modification.`, ou
  une ligne par erreur, la plus ancienne d'abord : `- js ligne 12, colonne 5
  (×3) : TypeError: x is undefined`, suivie de la première ligne de la pile si
  elle en a une, en retrait de quatre espaces (`    at draw (carte:14:3)`).
- `historique_carte { id }` : `Historique désactivé dans les réglages du
  projet.`, ou une ligne par version, la plus récente d'abord : `- v3,
  2026-12-21 10:04, Assistant : remplacements (js)`.
- `revenir_carte { id, version }` : remet le code et le manifeste de cette
  version (une nouvelle version « retour à la version n »). Réponse :
  `Carte {id} revenue à la version {n}.`
- `backend_carte { id, appeler?, donnees?, delai?, relancer? }` : l'état de son
  back-end et la fin de son journal ; `appeler` essaie une de ses fonctions
  ([back-end.md](back-end.md)).
- `essayer_carte { id, avec?, gestes?, taille?, theme?, attendre? }` : ouvre la
  carte **pour de vrai**, dans l'interface de Binome et dans le projet, y fait
  des gestes et rend l'image, le résultat de chaque geste, les erreurs, la
  console, les événements échangés pendant l'essai, ce qui est passé dans les
  tunnels et le texte affiché. Rien
  n'imite le canevas, donc un agent n'a pas à fabriquer de banc d'essai.
  - `avec` : jusqu'à 3 autres cartes, ouvertes à côté, pour essayer un échange ;
  - `gestes` : 30 au plus, dans l'ordre : `cliquer`, `double_cliquer`,
    `survoler`, `ecrire`, `touche`, `glisser`, `defiler`, `attendre`. La `cible`
    est un sélecteur, ou le texte ou l'étiquette d'un élément ; sinon `x` et
    `y`. Ce sont de vrais événements de souris et de clavier. Un geste raté dit
    pourquoi et arrête les suivants ;
  - `taille` : `carte` (celle du canevas) ou `telephone` (390 × 844) ;
    `theme` : `encre` ou `papier`.

  Les gestes changent vraiment l'état, les fichiers et le bus, au nom de
  l'agent. Une erreur survenue pendant l'essai est dans la réponse, sans
  message de plus dans le fil. Il faut un Chromium sur le PC, comme pour
  [navigateur.md](navigateur.md) ; il s'ouvre sans fenêtre, avec un profil
  jetable, et se ferme aussitôt. Sa page (`/?essai=<billet>`) porte un billet
  qui ne vaut que le temps de l'essai (`navigateur/essai.rs`,
  `web/src/components/Essai.tsx`).

`modifier_element` change le titre, la position et la taille d'une carte ;
`supprimer_element` la supprime (« Supprimer la carte « … » », approbation
`delete`).

## 6. Droits

**Lire et modifier d'autres éléments** : seulement ceux du manifeste (`lit`,
`modifie`). Une lecture se fait dans l'interface. Une modification part au
moteur (`POST /api/projects/{id}/cartes/{carte}/modifier { element, champs }`),
qui relit le manifeste (le sien fait foi), vérifie les champs (comme
`modifier_element`) et demande l'accord de l'humain selon le mode
d'approbation **`card`** (« Écriture d'une carte », nouvelle catégorie de
[securite.md](securite.md) § 2, « demander à chaque fois » par défaut) au nom
de l'agent créateur (son niveau de réglage, sa mémoire « la première fois ») ;
une carte de l'humain suit le réglage du projet. Une carte ne modifie ni un
canevas, ni le code, le manifeste ou les droits d'une autre carte, ni les
siens.

**Écrire dans la mémoire du projet** (`memoire` au manifeste) : `POST
/api/projects/{id}/cartes/{carte}/retenir { titre, texte, id? }` → `{ id }`, signé du nom
de la carte, avec le même accord `card`. Exception : une carte livrée avec Binome et
restée telle quelle n'attend pas l'accord, puisqu'elle n'écrit qu'au geste de l'humain.

**Enregistrer un fichier** (`fichiersEcrits`) demande l'accord `card`, sauf si
l'humain a choisi lui-même ce fichier pour cette carte, en la posant ou dans ses
réglages (`fichiersConfies`, avec ce que le modèle range à côté sous le même nom,
comme `{{fichier}}.psd`), et que la carte a encore exactement le code et le
manifeste de son modèle. Dès qu'on change l'un des deux, ou pour tout autre fichier,
elle redemande. Ce choix ne se copie, ne s'exporte et ne se restaure pas ; un agent
ne peut pas le donner.
Comme un agent, une carte ne change pas une note épinglée ; les secrets sont masqués.

**Réseau**, à deux niveaux (décision de Maître), puis carte par carte. Le mode
effectif d'une carte est celui de son canevas, sinon du canevas parent, et
ainsi de suite ; sinon le réglage `cardNetwork` du projet, sinon celui de
l'application :

| Mode | Effet |
| --- | --- |
| `ask` (défaut) : carte par carte | une carte dont le manifeste demande le réseau attend l'accord de l'humain |
| `all` : toutes les cartes | les cartes du canevas (et de ses sous-canevas qui héritent) ont d'office les origines de leur manifeste ; un témoin le rappelle dans la barre du canevas (« Réseau des cartes : libre »), sans fenêtre à fermer |
| `none` : aucune | aucune carte n'a le réseau, et rien n'est demandé |

Une carte n'a jamais que les origines de son manifeste (`*` pour tout). En mode
`ask`, elle les a si `reseauAccorde` est exactement la liste du manifeste : un
manifeste qui change redemande. La demande :

- carte d'un agent : à sa création ou au changement de son manifeste, le moteur
  demande l'approbation `network` (« La carte « Météo » demande le réseau :
  https://api.exemple.fr ») au nom de l'agent créateur, selon son mode
  (`ask`, `first`, `auto`, voir [securite.md](securite.md)) ; une seule
  demande à la fois par carte. Accordée : `reseauAccorde` ; refusée :
  `reseauRefuse` (plus redemandée pour ces origines) ;
- toute carte : son en-tête montre « Réseau demandé » et un bouton
  « Autoriser le réseau », qui écrit `reseauAccorde` (l'humain décide
  directement). « Réseau refusé » s'affiche après un refus.

Le mode d'un canevas se règle dans « Options du canevas » (« Réseau des cartes » : hérité,
carte par carte, toutes les cartes, aucune) ; il est rangé dans le document du
projet (`canvases/{id}.cardNetwork`), que seul l'humain modifie (les agents et
les cartes n'ont aucun outil pour cela).

## 7. Demander à un agent

`binome.demander(question, agent?)` → `POST
/api/projects/{id}/cartes/{carte}/demander { question, agent? }` : le message
`[carte « titre »] question` part dans le fil au nom de la carte, remis à
l'agent nommé (nom ou id), sinon au créateur, sinon à l'agent par défaut du
projet. Rien ne part après un arrêt d'urgence ni dans un projet archivé
(comme un message de Binome) ; 5 demandes par minute et par carte au plus
(« Trop de demandes : 5 par minute au plus. »). Question vide ou de plus de
4000 caractères : refusée.

## 8. Erreurs

Le pont remonte `window.onerror`, les promesses rejetées sans `catch`,
`console.error` et le gel : `{ message, champ, ligne, colonne, pile }` (`champ`
: `js`, `html` ou `bibliotheque`, ligne comptée dans ce champ ; `bus` pour un
refus du bus, rangé par le moteur lui-même, § 12). L'interface les
envoie au moteur (`POST /api/projects/{id}/cartes/{carte}/erreurs`, une fois
par erreur distincte et par chargement), qui garde par carte les 50 dernières
erreurs distinctes (même message, champ et ligne : le compte augmente) depuis
la dernière modification du code. À la **première** erreur après une
modification, l'agent créateur reçoit, de Binome :

> @Assistant La carte « Météo » ({id}) a une erreur : TypeError: x is undefined (js ligne 12). Lis le détail avec erreurs_carte et corrige-la avec modifier_carte.

Rien après un arrêt d'urgence ni dans un projet archivé. Une modification du
code vide la liste. L'en-tête de la carte montre le nombre d'erreurs ; un
clic les liste.

## 9. Thème

Chaque carte charge `/binome.css` : polices, jetons et composants de
[theme.md](theme.md) ; une carte en HTML simple est déjà dans le thème.
`data-theme` suit le thème de l'interface (absent avec « Système » : la carte
suit le système comme l'interface), l'accent propre du projet est passé par le
pont, et un changement de thème est envoyé à la carte sans la recharger.

`binome.theme` : `nom` (`encre`, `papier` ou `systeme`), `sombre` (booléen),
`couleur("accent-surface")` (la valeur calculée d'un jeton, `rgb(…)`, pour
Chart.js ou D3), `surChangement(f)`.

**Une carte qui écrit ses propres couleurs est signalée.** Heuristique simple
(`binome_core::cartes::couleurs_en_dur`) : dans le CSS (champ `css`, blocs
`<style>` et attributs `style` du HTML), les valeurs des déclarations qui
contiennent une couleur hexadécimale, une fonction de couleur (`rgb()`,
`hsl()`, `oklch()`…) ou un nom de couleur ; dans le HTML, les attributs
`fill`, `stroke`, `color` et `bgcolor` ; dans le JavaScript, les chaînes qui
sont une couleur hexadécimale ou contiennent une fonction de couleur.
`transparent`, `currentColor`, `inherit` et `var(--…)` passent. Les cinq
premières trouvées sont rangées dans `couleursPropres` (par le moteur, à
chaque changement du code, d'où qu'il vienne) ; l'en-tête de la carte montre
« Couleurs propres » avec la liste, et l'agent lit à la fin de la réponse de
`creer_carte` et `modifier_carte` : ` Attention : la carte écrit ses propres
couleurs (#ff0000, rgb(0, 0, 0)) ; prends les jetons de /binome.css
(var(--accent-surface), var(--text)…) ou binome.theme.couleur().`

## 10. Historique du code

**Activé par défaut** (réglage `cardHistory`, application et projet). Le moteur
range une version de chaque carte à chaque changement de son code ou de son
manifeste, d'où qu'il vienne (outil d'un agent, éditeur de l'humain, retour à
une version), si le code diffère de la dernière version : table
`card_versions` du `journal.sqlite` du projet (`card`, `n`, date, acteur,
résumé, `html`, `css`, `js`, `manifeste`). 200 versions par carte au plus (les
plus anciennes partent). Résumés : « création », « remplacements (html, js) »,
« manifeste », « modifiée par l'humain », « retour à la version n ».

HTTP : `GET /api/projects/{id}/cartes/{carte}/versions` (la plus récente
d'abord : `n`, `at`, `actorId`, `actorName`, `summary`), `GET …/versions/{n}`
(le code, et le manifeste en JSON dans `manifest`), `POST
…/versions/{n}/retour { nom? }` (au nom de l'humain). L'agent qui casse une carte
ne perd rien : `historique_carte`, puis `revenir_carte`.

## 11. Interface

- En haut du canevas, une ligne : le chemin, Annuler et Rétablir, « Notifier
  l'agent », et « Options du canevas » (« Réseau des cartes », observations).
  En bas : Note, Carte (vide, son éditeur ouvert), Modèle, Sous-canevas,
  « Demander à l'agent », et le zoom. Un nouvel élément se pose à la place libre
  la plus proche (`web/src/place.ts`), amenée dans la vue.
- La carte : un en-tête avec son titre et ses actions en icônes, au survol, à la
  sélection et au focus : « Réglages », « Code », « Recharger », « Agrandir »
  (« Réduire »), « Plein écran » (§ 14), « Supprimer » ; une carte de moins de
  320 px les range dans un menu. Dessous, les marques (réseau, couleurs propres,
  erreurs) s'il y en a. Le cadre de la carte reçoit la souris : on la déplace
  par l'en-tête. Sans code, elle n'a pas de cadre : elle dit quoi faire et
  propose « Écrire son code ».
- La page d'une carte a 16 px de marge ; `body { margin: 0 }` la retire.
- L'éditeur (CodeMirror 6, licence MIT, embarqué et chargé à la demande) :
  onglets HTML, CSS, JS et Manifeste, « Appliquer » (une seule modification,
  donc une seule version), « Fermer », et l'historique avec « Revenir à cette
  version ». La coloration prend les jetons du thème. Le manifeste est vérifié
  et normalisé par le moteur avant d'être écrit (`POST /api/cartes/manifeste
  { manifeste }` → `{ manifeste }`, ou 400 avec le message de
  `Manifest::lire`) : l'interface ne recopie pas ces règles. « Appliquer »
  écrit chaque texte par différence (`LoroText.update`) : ce qu'un agent a
  changé ailleurs dans le même code reste. Un point marque l'onglet modifié ;
  fermer avec du code non appliqué demande une seconde fois ; si le code change
  ailleurs pendant ce temps, l'éditeur le dit et propose de le reprendre.
- Les touches Suppr et Retour arrière ne suppriment pas l'élément choisi quand
  le focus est dans un champ, un éditeur de code ou une fenêtre.
- Réglages : « Réseau des cartes » (`cardNetwork`) et « Historique du code des
  cartes » (`cardHistory`) dans la rubrique « Cartes » de l'application et dans
  « Comportement » pour le projet (pas au niveau de l'agent).

## 12. Bus d'événements (4b)

Comment choisir entre valeur partagée, événement et question, et les types de
données communs : [echanges.md](echanges.md). Ce paragraphe décrit le transport.

Les cartes se parlent par un bus standard, routé par le moteur : un événement
traverse les onglets et les sous-canevas, et les agents le voient. Tout le
calcul est en Rust (`binome_core::bus` : sujets, schémas, portées, routage,
débit, dernières valeurs, historique) ; le moteur le branche sur ses routes, le
WebSocket, le journal et les outils (`crates/binome-server/src/bus.rs`).

**L'événement** :

```json
{ "sujet": "projet/curseur", "donnees": { "valeur": 3 },
  "de": { "id": "carte:c1", "nom": "carte « Curseur »" },
  "portee": "projet", "horodatage": 1766311200123 }
```

`de` : une carte (`carte:{id}`, « carte « titre » ») ou un agent (son id et son
nom). `horodatage` : millisecondes depuis 1970, strictement croissantes dans
un projet (deux événements n'ont jamais le même : il sert de curseur). Un
événement vers un canevas porte aussi `canevas` (son id).

**La portée** (`portee`) :

| Portée | Qui le reçoit |
| --- | --- |
| `canevas` (défaut d'une carte, sauf pour un sujet `projet/…`) | les cartes du canevas de la carte qui publie |
| `projet` (défaut d'un agent, et des sujets `projet/…`) | les cartes de tous les canevas et sous-canevas |
| l'id d'un canevas (pour un agent : son id ou son nom) | les cartes de ce canevas ; inconnu : « Canevas introuvable : « x ». » |

Un agent n'a pas de canevas : `canevas` lui est refusé (« Un agent n'a pas de
canevas : donne la portée projet, ou l'id ou le nom d'un canevas. »).

**Publier** (`binome.emettre` → `POST /api/projects/{id}/cartes/{carte}/emettre
{ sujet, donnees, portee? }` → l'événement ; `publier_evenement` pour un
agent). Dans l'ordre, le moteur vérifie :

1. le sujet (1 à 200 caractères, sans espace) — 400 ;
2. pour une carte, que `manifeste.publie` le déclare (« La carte n'a pas le
   droit de publier « x » : ajoute-le à manifeste.publie. ») — 403 ;
3. la portée — 400 ;
4. le débit : `busRate` événements par seconde (fenêtre glissante d'une
   seconde) par carte, ou par agent (« Trop d'événements : 50 par seconde au
   plus. ») — 429 ;
5. la donnée : 64 Kio au plus en JSON, et les schémas du sujet — celui que la
   carte qui publie déclare dans `publie`, et ceux des cartes qui le reçoivent
   (`ecoute`). La première faute refuse l'événement, en français : « Donnée
   refusée pour « curseur » : elle ne respecte pas le schéma de la carte
   « Jauge » (c2, manifeste.ecoute) à /valeur : doit valoir au plus 10. » — 400.
   Les schémas suivent JSON Schema (brouillon 2020-12 par défaut, crate
   `jsonschema` sans résolution réseau ni fichier : un `$ref` externe est
   refusé).

Un refus d'une carte est rangé comme une erreur de la carte (champ `bus`,
§ 8) : l'agent qui l'a créée est prévenu à la première, et la lit avec
`erreurs_carte` ; l'en-tête de la carte la montre. Côté carte, la promesse
rejette avec le même message ; non attrapée, elle ne compte pas une seconde
fois. Un agent reçoit l'erreur en réponse de son outil.

Accepté, l'événement devient la **dernière valeur** de son sujet pour ce qu'il
atteint (un canevas, ou tout le projet), entre dans l'historique (les 1000
derniers du projet), est rangé dans le journal du projet (table
`bus_dernieres`, une ligne par sujet et canevas : la dernière valeur survit à
un redémarrage du moteur) et part sur le WebSocket : `{ "type": "bus",
"evenement": {…}, "cartes": ["c2", "c3"] }`, avec les cartes qui le reçoivent
(celles qui l'écoutent là où va la portée, calculées par le moteur).
Chaque onglet le passe aux cartes de la liste qu'il affiche ; la carte qui
publie le reçoit aussi si elle écoute ce sujet (ses autres onglets restent à
jour).

**Écouter** (`binome.ecouter(sujet, f)` → `GET …/cartes/{carte}/ecouter?sujet=…&historique=n`
→ `{ derniere, historique }`). `manifeste.ecoute` doit déclarer le sujet (« La carte
n'écoute pas « x » : ajoute-le à manifeste.ecoute. », 403). Le moteur rend la
plus récente des dernières valeurs que la carte peut voir (vers son canevas, ou
vers tout le projet), sauf si son propre schéma la refuse ; `null` sans valeur.
Une carte n'a donc pas besoin d'être ouverte au bon moment : celle d'un
sous-canevas que personne n'a ouvert reçoit la dernière valeur à son
ouverture. Le pont donne à chaque abonné les événements de son sujet plus
récents que le dernier qu'il a vu (une dernière valeur qui arrive après un
événement en direct est ignorée), en copie ; un abonné qui plante est signalé
comme une erreur `js`, les autres reçoivent quand même.

**Réglage** (héritage à trois niveaux, [securite.md](securite.md) § 3) :

| Réglage (clé JSON) | Application (défaut) | Projet | Agent |
| --- | --- | --- | --- |
| Bus des cartes : événements par seconde et par carte (`busRate`) | 50 | oui | oui : celui de l'agent créateur pour ses cartes, et pour lui-même |

De 1 à 1000 (refusé en 400 sinon). Une carte de l'humain suit le projet.

**Outils MCP** (tous les agents qui ont les outils) :

- `publier_evenement { sujet, donnees?, portee? }` : `Événement « curseur »
  publié (projet, horodatage 1766311200123) : 2 cartes le reçoivent.`
  (`canevas « Firmware »` pour un canevas ; `aucune carte ne le reçoit`,
  `1 carte le reçoit`). Refusé dans un projet archivé (outil d'écriture).
- `lire_evenements { sujet?, depuis?, nombre? }` : les `nombre` (20 par
  défaut, de 1 à 100) derniers événements, d'un sujet, publiés après
  l'horodatage `depuis`, le plus ancien d'abord : `- 1766311200123 ·
  projet/curseur · projet · de carte « Curseur » : {"valeur":3}` (donnée en
  JSON, coupée à 500 caractères). Aucun : `(aucun événement)`.
- `lister_sujets {}` : chaque sujet déclaré par une carte ou publié, trié :

  ```
  - projet/curseur
    publié par : carte « Curseur » (c1)
    écouté par : carte « Graphique » (c2, avec schéma)
    dernière valeur (projet, horodatage 1766311200123, de carte « Curseur ») : {"valeur":3}
  ```

  Aucun : `(aucun sujet)`.
- `guide_echanges {}` et `appeler_carte { … }` : voir [echanges.md](echanges.md) § 6.
- `observer_element { sujet, action, … }` : voir [notifier.md](notifier.md) § 3 ;
  l'agent est prévenu quand le sujet a été publié, après le délai de calme
  (une rafale ne donne qu'un message).

Exemple : la carte « Brochage » du sous-canevas Électronique publie
`projet/brochage` avec la portée `projet` ; la carte « Configuration » du
sous-canevas Firmware l'écoute et se met à jour, même si personne n'a ouvert
ce sous-canevas depuis.

## 13. Consigne des agents

Après la phrase du canevas, un agent qui a les outils lit : « Tu peux créer des
cartes interactives en HTML, CSS et JavaScript (creer_carte), les lire
(lire_carte), les corriger par remplacements ciblés (modifier_carte), lire
leurs erreurs (erreurs_carte), leur historique et revenir à une version
(historique_carte, revenir_carte). Dans une carte, l'objet binome donne
l'état partagé (binome.etat.lire, ecrire, surChangement), les éléments du
manifeste (binome.canevas.lire, modifier), binome.demander, binome.taille et
binome.theme. La carte charge déjà /binome.css : sers-toi de ses classes et de
ses jetons (var(--accent-surface), var(--text)…) et de
binome.theme.couleur(), sans écrire tes propres couleurs. Bibliothèques
locales (manifeste.bibliotheques) : chart.js, d3, mermaid, donnees, plan. Une carte n'a pas le réseau,
sauf origines déclarées dans manifeste.reseau et accordées par l'humain. Quand
une carte a une erreur, tu reçois un message : corrige-la. Les cartes se
parlent en temps réel par un bus, avec des échanges standard : lis
guide_echanges avant d'écrire des cartes qui communiquent, et n'invente pas ton
propre protocole. […] » (les façons d'échanger, voir [echanges.md](echanges.md)),
puis : « Une carte lit les fichiers du dossier de travail (chemins relatifs,
ou /dossiers/<nom>/… pour un dossier supplémentaire) que ses motifs déclarent
dans manifeste.fichiers (par exemple meca/**/*.step) :
binome.fichiers.lire(chemin) rend un texte, ou un ArrayBuffer pour un
binaire ; lister(motif) rend les fichiers et leur taille ; url(chemin) donne
une adresse pour <img> ou une bibliothèque ; surChangement(motif, f) appelle f
quand ils changent sur le disque, pour que la carte se recharge seule.
binome.fichiers.ecrire(chemin, contenu) écrit, avec l'accord de l'humain, ce
que manifeste.fichiersEcrits permet, dans un dossier en écriture. »

Le schéma du manifeste de `creer_carte` et `modifier_carte` décrit aussi
`fichiers` et `fichiersEcrits`.

Sa façon de travailler est ailleurs, dans un texte que l'humain peut récrire
(`agentGuidance`, voir [conversation.md](conversation.md)) : c'est lui qui lui
demande de travailler dans le vrai canevas, sans banc qui l'imite, et d'essayer
chaque carte avec `essayer_carte`.

## 14. Fichiers liés, agrandir et plein écran (4c)

Une carte montre et suit des fichiers du projet : une pièce STEP, une note,
une image, des mesures. Elle ne voit que ce que ses motifs déclarent.

### Chemins et motifs

Vu d'une carte, un chemin est relatif au **dossier de travail** du projet
(`notes/a.txt`, ou `/projet/notes/a.txt`), ou commence par
`/dossiers/<nom>/…` pour un **dossier supplémentaire** (docs/dossiers.md). Le
moteur (`binome_core::fichiers`) refuse `..`, `\`, un caractère de contrôle,
un chemin absolu ailleurs et un chemin de plus de 1000 caractères ; il retire
`.` et les `/` doublés. Les messages disent quoi faire (« Chemin hors du
dossier de travail et des dossiers supplémentaires : « x ». Écris-le relatif
au dossier de travail, ou /dossiers/<nom>/…. »).

Un motif suit les mêmes règles, avec `*` (dans un nom), `?` (un caractère),
`**` (seul entre deux `/` : zéro, un ou plusieurs dossiers) et `{a,b}` (sans
imbrication). Le moteur le traduit en une expression régulière (crate
`regex`) qu'il donne aussi à la carte (`fichiers.motif`), pour qu'elle trie
les changements sans recopier ces règles.

**Sur le disque** (`crates/binome-server/src/fichiers`, réutilisable par le
chantier 7) : chaque chemin est résolu (`canonicalize`) et doit rester sous sa
racine, ce qui écarte un lien symbolique qui mène dehors ; `lister` ne suit
pas les liens (`walkdir`), parcourt 100 000 entrées et 32 niveaux au plus.

**Les dossiers d'une carte** : le dossier de travail et les dossiers
supplémentaires que voit l'agent qui l'a créée ; tous ceux du projet pour une
carte de l'humain ; aucun dossier supplémentaire si son créateur a quitté le
projet. Un dossier en lecture seule le reste pour la carte.

### Lire, lister, écrire

Routes de l'interface (le pont de l'interface les appelle pour la carte) :

| Route | Rôle |
| --- | --- |
| `GET …/cartes/{carte}/fichiers/lire?chemin=` | `{ sorte: "texte", texte }`, `{ sorte: "binaire", base64 }`, ou au-delà de 1 Mio `{ sorte: "url", url, taille, texte }` |
| `GET …/fichiers/url?chemin=` | `{ url }` |
| `GET …/fichiers/lister?motif=` | `{ fichiers: [{ chemin, taille }] }` |
| `GET …/fichiers/motif?motif=` | `{ motif, expression }` |
| `POST …/fichiers/ecrire { chemin, texte \| base64 }` | 204 après l'accord de l'humain ; 64 Mio au plus |
| `POST …/documents/deposer?nom=&type=` | le corps est le document ; rend sa référence ; 512 Mio au plus |
| `GET …/documents/url?document=&nom=&type=` | `{ url }` |

Lire ou lister hors des motifs : 403 « La carte n'a pas le droit de lire « x » :
ajoute un motif à manifeste.fichiers. » ; un fichier absent : 404.
**Écrire** demande, dans l'ordre : un chemin valide, un projet non archivé, un
motif de `fichiersEcrits`, un contenu valide, la taille, un dossier en écriture,
puis l'approbation `card` (« La carte « X » veut écrire le fichier
notes/a.txt », réglable comme les autres, docs/securite.md). Les dossiers
manquants sont créés sous la racine.

**Gros fichiers.** Au-delà de 1 Mio, le contenu ne passe pas par
`postMessage` : la carte le charge par
`/f/{jeton}/projet/…` (ou `/f/{jeton}/dossiers/<nom>/…`) sur l'origine des
cartes. Le jeton (aléatoire, autre que le billet de sa page) vaut pour cette
carte et ce lecteur (le PC, ou un appareil associé) seuls, tant que le moteur
tourne et que l'appareil n'est pas révoqué ; le manifeste est relu à chaque requête ;
la réponse est envoyée par morceaux de 64 Kio, avec
`Access-Control-Allow-Origin: *`, `nosniff`, `no-store` et
`Content-Security-Policy: sandbox; default-src 'none'`. Tout refus répond 404.

### Surveillance

Le moteur surveille (crate `notify`, module `surveillance`, réutilisable) le
dossier de base de chaque motif des cartes qui ont des fichiers (récursif si
le motif a `**` ou plusieurs niveaux) ; si ce dossier n'existe pas encore, son
plus proche parent, jusqu'à ce qu'il apparaisse. Les événements sont **groupés**
(150 ms de calme, 1 s au plus) ; une simple lecture ne compte pas (pas de
boucle quand une carte relit). Le moteur envoie alors aux onglets
`{ type: "fichiers", changements: [{ carte, chemins: [{ chemin, existe }] }] }`,
pour les seules cartes dont un motif correspond ; l'interface le passe à la
carte, qui appelle ses abonnés de `surChangement`. Les cibles se recalculent
quand une carte à fichiers change et après chaque groupe.

### Agrandir et plein écran

« Agrandir » met la carte à la taille du canevas : le monde ne bouge plus, les
autres éléments et les curseurs se replient (masqués, sans quitter la page :
leurs cartes ne se rechargent pas), la carte garde sa place dans le document et
ne se recharge pas ; on ne la déplace ni ne la redimensionne. « Plein écran »
l'agrandit et met le canevas en plein écran (`requestFullscreen`). **Échap**
la rend à sa taille, que la touche vienne de la page, de la carte (signal
`echap` du pont) ou du navigateur qui quitte le plein écran ; changer de
canevas aussi.

### Déposer et coller

Glisser un fichier dans le canevas le **copie** dans le dossier de travail,
sous le dossier des fichiers déposés (réglage `dropFolder`, application et
projet, par défaut `deposes`, relatif, sans `..` ni dossier caché), sous un
nom libre (`photo.png`, puis `photo (2).png`…, jamais d'écrasement ; le nom
est nettoyé : 120 caractères et 240 octets au plus, sans caractère de
contrôle ni point de tête), et pose à
l'endroit du dépôt une carte Fichier qui le montre et le suit (voir
[fichier.md](fichier.md)). L'original n'est
jamais déplacé (le navigateur n'en donne qu'une copie). Certains
s'ouvrent dans leur modèle : `.csv` et `.tsv` dans Tableau, `.mmd` et `.mermaid`
dans Diagramme, `.dxf` dans Vue 2D, `.step`, `.stl`, `.3mf`, `.obj`, `.glb` et
leurs pareils dans Vue 3D, `.kicad_sch` et `.kicad_pcb` dans Électronique. Plusieurs fichiers :
une carte chacun, en cascade.

Coller une image dans le canevas (hors d'un champ) la copie de même et pose sa
carte au centre de la vue. Collée ou déposée dans la conversation, elle se joint
au message (voir [captures.md](captures.md)).

Route : `POST /api/projects/{id}/fichiers/deposer?nom=&canevas=&x=&y=`, le
corps est le fichier (lu en flux, 2 Gio au plus) → `{ chemin, carte }`
(`carte` : `null` sans `canevas`). Un projet archivé refuse (403), un canevas
inconnu aussi (404).

## Tests

| Niveau | Ce qui est vérifié |
| --- | --- |
| Unitaires (`binome-core`, `cartes`, `ops`) | manifeste, origines, remplacements, couleurs en dur, mode réseau hérité des canevas, état du réseau, CSP, page (échappements, lignes), opérations sur une carte |
| Unitaires (`binome-core`, `bus`) | sujets et leurs bornes, `publie`/`ecoute` (liste ou schémas), validation d'un schéma en français, portées, routage vers les cartes qui écoutent, schémas de celle qui publie et de celles qui reçoivent, taille, horloge croissante, débit sur une seconde glissante, dernière valeur par sujet et canevas, historique (sujet, `depuis`, nombre, 1000 au plus), rechargement |
| Unitaires (`binome-store`) | réglages `cardNetwork`, `cardHistory` et `busRate` à trois niveaux, versions des cartes (ajout, limite, lecture), dernières valeurs du bus |
| Unitaires (`binome-server`, `cartes`) | erreurs (nettoyage, description, compte, limite), résumés, une demande de réseau à la fois, 5 questions par minute, l'acteur d'une carte |
| Intégration (`tests/chat/bus.rs`) | une carte en pilote une autre d'un autre sous-canevas (portées projet, canevas, id), dernières valeurs, manifeste, refus rangés et créateur prévenu, schémas (carte et agent), débit du créateur et de l'agent, outils `publier_evenement`, `lire_evenements`, `lister_sujets`, projet archivé, dernière valeur après un redémarrage, observation d'un sujet (message, sous-agent) |
| Intégration (`tests/chat/cartes.rs`) | chaque outil MCP avec ses erreurs ; historique et retour ; erreurs et message au créateur ; demande du réseau et approbation ; `modifier` et `demander` d'une carte ; projet archivé ; origine des cartes (page, en-têtes, CSP, billets, hôte, fichiers statiques, rien d'autre) ; vérification d'un manifeste |
| Intégration (`tests/chat/essai.rs`), navigateur (`e2e/echanges.spec.ts`) | `essayer_carte` : gestes, refus, image, console, erreurs, événements, billet, taille de téléphone ; avec un faux Chromium, puis pour de vrai |
| Front (`cartes/pont-carte.ts`, `cartes/pont.ts`, `cartes/droits.ts`, `cartes/garde.ts`, `sync.ts`) | les deux côtés du pont avec un `postMessage` simulé : appels, réponses, sources refusées, limites, état, thème, erreurs, bus (émettre, s'abonner, dernière valeur, ordre, refus) ; droits ; chien de garde ; remise des événements du bus |
| Unitaires (`binome-core`, `fichiers`) | chemins et leurs refus, motifs (`*`, `?`, `**`, `{a,b}`) et leurs expressions, base et récursivité, motifs du manifeste, noms libres d'un dépôt, texte ou image, tailles lisibles, dossier des fichiers déposés |
| Unitaires (`binome-server`, `fichiers`, `surveillance`) | racines, liens symboliques qui sortent, lecture seule, dossiers créés à l'écriture, liste bornée, gros fichiers, dépôt sans écrasement ni reste en cas d'échec ; regroupement des rafales, événements ignorés, surveillance d'un dossier temporaire (création, dossier qui apparaît après coup) |
| Intégration (`tests/chat/fichiers.rs`) | lire, lister et refus (motifs, `..`, lien symbolique) ; dossiers supplémentaires selon le créateur ; gros fichier par son adresse sur l'origine des cartes ; écrire avec accord, refus et projet archivé ; approbation automatique ; messages d'un changement sur le disque ; dépôt et sa carte ; réglage `dropFolder` ; outils et manifeste |
| Navigateur (`e2e/fichiers.spec.ts`) | une carte liée à un fichier texte le relit quand il change sur le disque, sans se recharger ; agrandir, Échap (page et carte), plein écran ; un fichier glissé est copié (sans écrasement) et sa carte le montre et le suit ; une image collée dans le canevas |
| Navigateur (`e2e/cartes.spec.ts`) | une carte qui affiche un état partagé modifié par un agent ; une carte qui tente `fetch` vers l'API et lit `parent.document`, et échoue ; une carte qui boucle est figée et se recharge ; l'éditeur et le retour à une version ; `e2e/bus.spec.ts` : une carte « Curseur » du sous-canevas Électronique pilote, par la portée projet, une carte « Graphique » du sous-canevas Firmware ouvert dans un autre onglet, et la dernière valeur arrive à une carte créée après coup et après un rechargement |

## Ce qui reste

- Le modèle « Fichier », KaTeX et Three.js
  (chantiers 8 et 13).
- Fichiers : pas de requêtes partielles (`Range`) sur `/f/…` (une vidéo se
  charge en entier) ; un changement des dossiers supplémentaires ne recale la
  surveillance qu'au prochain changement d'une carte à fichiers ou du disque ;
  la surveillance suit les limites d'inotify du système
  (`fs.inotify.max_user_watches`).
- Bus : l'historique des événements (pour `lire_evenements`) est en mémoire ;
  après un redémarrage, il repart des dernières valeurs. Pas de sujets à motifs
  (`projet/*`) : chaque sujet est déclaré. Un sujet observé dont la carte
  publie sans cesse (sans jamais 1 seconde de calme) ne déclenche pas : le
  délai attend le calme.
- Limites connues de l'isolement : hors de Chromium, WebRTC n'est fermé que
  par le pont (§ 2), qu'une carte malveillante habile pourrait contourner.
  Interface lancée par `npm run dev` : sa page n'a pas la politique
  `frame-src` du moteur. Le chien de garde suppose
  l'isolement des sites de Chromium (le défaut sur ordinateur) ; sans lui, une
  boucle fige aussi l'interface.
- La carte de validation reste dans le fil (pas encore un élément du canevas).
- Rust et WebAssembly : tout le calcul des cartes est en Rust dans le moteur
  (manifeste, origines, remplacements, couleurs en dur, droits, CSP, page) ;
  l'interface n'en garde qu'un miroir de quelques lignes (le mode réseau d'un
  canevas, pour sa barre). Les calculs de la page restent en JavaScript,
  mesure à l'appui ([rust.md](rust.md) § 8) ; une carte, elle, peut porter son
  module Rust.
- Un changement du réglage `cardNetwork` du projet ou de l'application compte
  au prochain chargement d'une carte (celui d'un canevas la recharge tout de
  suite).
