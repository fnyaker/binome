# Cartes HTML/JS interactives (chantier 4a)

Un agent (ou l'humain) construit des **cartes** : des éléments du canevas
écrits en HTML, CSS et JavaScript libres, qui forment un tableau de bord propre
au projet. La seule limite est la sécurité : une carte ne voit que ce que le
**pont** `binome` lui donne. Elle ne voit ni le jeton, ni l'API, ni le DOM de
l'application, et n'a pas le réseau sans l'accord de l'humain.

Cette partie (4a) livre la carte isolée, son pont, ses droits, ses erreurs, son
historique et les outils des agents. Le bus d'événements (`emettre`,
`ecouter`) vient avec la partie 4b, les fichiers liés et le plein écran avec la
partie 4c ; `binome.flux.lancer` avec le chantier 11.

## 1. Modèle

Un nouvel élément, `kind: "carte"`, dans `elements` (schéma dans
`crates/binome-core/src/schema.rs`, opérations dans `ops.rs`, règles des cartes
dans `cartes.rs`) :

| Champ | Type Loro | Rôle |
| --- | --- | --- |
| `text` | texte | le titre (comme une note) |
| `html`, `css`, `js` | textes | le code, coopératif comme tout texte |
| `manifeste` | valeur (objet JSON) | les droits que la carte demande (§ 6) |
| `etat` | carte Loro (clé → valeur JSON) | l'état partagé, synchronisé entre onglets et agents |
| `createur` | texte, facultatif | l'id de l'agent qui l'a créée (absent : l'humain) |
| `reseauAccorde` | liste, facultative | les origines que l'humain a accordées (§ 6) |
| `reseauRefuse` | liste, facultative | les origines qu'il a refusées : plus redemandées tant que le manifeste ne change pas |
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
  "bibliotheques": ["chart.js", "d3"]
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
- une autre clé est refusée (« Clé inconnue dans le manifeste : « x ». Clés
  possibles : lit, modifie, reseau, bibliotheques. »), pour qu'une faute de
  frappe ne passe pas inaperçue.

## 2. Rendu et isolement

Une carte s'affiche dans une `iframe sandbox="allow-scripts"`, **sans**
`allow-same-origin` (son origine est opaque), servie par une **seconde
origine** du moteur :

- port : celui du moteur + 1 (`--port-cartes`, `BINOME_PORT_CARTES`) ;
- nom : l'autre nom de la machine locale (`localhost` quand l'interface est
  ouverte sur `127.0.0.1`, et inversement). La carte est ainsi sur un autre
  **site** que l'interface : Chromium la fait tourner dans un autre processus,
  et une carte qui boucle ne fige pas l'interface (§ 4).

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
font-src O; img-src O data: blob:{réseau}; media-src data: blob:; connect-src {réseau ou 'none'};
form-action 'none'; base-uri 'none'; frame-src 'none'; worker-src 'none'
```

Sans réseau (le défaut), `connect-src 'none'` : `fetch`, `XMLHttpRequest`,
`WebSocket` et `EventSource` échouent. Avec le réseau (§ 6), `connect-src` et
`img-src` reçoivent les origines accordées (`*` : toutes). Le JavaScript
inline est permis : c'est ce qu'est une carte, et elle est isolée par le
bac à sable et la CSP, pas par l'interdiction du script.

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

KaTeX et Three.js viendront avec les modèles de cartes (chantier 13). Une carte
peut aussi écrire elle-même `<script src="/bibliotheques/d3.js">`.

## 4. Le pont `binome`

`/pont.js` est chargé avant tout le reste et définit `window.binome`. Il parle à
l'interface par `postMessage` ; chaque côté vérifie la source (`event.source`
est la fenêtre de la carte, ou son parent).

| Fonction | Rôle |
| --- | --- |
| `binome.carte` | `{ id, titre }` |
| `binome.etat.lire(clé?)` | l'état (une copie), ou la valeur d'une clé ; synchrone, disponible dès la première ligne |
| `binome.etat.ecrire(clé, valeur)` | écrit une clé (valeur JSON ; `undefined` ou `null` la retire) ; promesse |
| `binome.etat.surChangement(f)` | `f(état)` à chaque changement, d'où qu'il vienne (autre onglet, agent, la carte) ; rend de quoi se désabonner |
| `binome.canevas.lire(id)` | `{ id, sorte, texte, x, y, largeur, hauteur }` (et `etat` pour une carte), si `id` est dans `lit` ou `modifie` |
| `binome.canevas.modifier(id, champs)` | `texte`, `x`, `y`, `largeur`, `hauteur` d'un élément de `modifie` ; suit l'approbation `card` (§ 6) |
| `binome.demander(question, agent?)` | un message à un agent (§ 7) |
| `binome.taille(largeur, hauteur)` | redimensionne la carte (120 à 4000 × 60 à 4000 pixels) |
| `binome.theme` | `{ nom, sombre, couleur(jeton), surChangement(f) }` (§ 9) |
| `binome.emettre`, `binome.ecouter` | bus d'événements : rejettent « Le bus d'événements arrive avec la partie 4b. » |
| `binome.flux.lancer` | rejette « Les flux arrivent avec le chantier 11. » |

Une promesse rejetée porte un message en français (« La carte n'a pas le droit
de lire « x » : ajoute-le à manifeste.lit. »).

**Messages** (champ `binome: 1` partout) :

| Sens | Message |
| --- | --- |
| carte → interface | `{ n, op, args }` : appel (`op` : `etat.ecrire`, `canevas.lire`, `canevas.modifier`, `demander`, `taille`) |
| interface → carte | `{ n, ok: true, valeur }` ou `{ n, ok: false, erreur }` : réponse |
| interface → carte | `{ evenement: "etat", etat }`, `{ evenement: "theme", theme }` |
| carte → interface | `{ signal: "pret" }`, `{ signal: "battement" }`, `{ signal: "erreur", erreur }` |

**Limites** (le pont de l'interface, `web/src/cartes/pont.ts`) : 50 appels par
seconde et par carte (au-delà : « Trop d'appels : 50 par seconde au plus. »),
une clé d'état de 1 à 200 caractères, une valeur de 64 Kio au plus une fois en
JSON.

**Qui écrit ?** `etat.ecrire` et `taille` sont des modifications de la carte
elle-même, faites par l'interface au nom de l'humain qui l'affiche (comme s'il
avait bougé la carte). `canevas.modifier` et `demander` passent par le moteur
(§ 6 et 7), au nom de la carte (acteur système `carte:{id}`, nommé
« carte « titre » »).

**Chien de garde.** Le pont envoie un battement toutes les 500 ms. Sans
battement pendant 5 secondes (10 au premier chargement) alors que la page est
visible, l'interface **fige** la carte : son cadre est retiré (ce qui arrête
la boucle), la carte affiche « Carte figée : elle ne répondait plus. » et un
bouton « Recharger ». Le gel compte comme une erreur (§ 8).

## 5. Outils MCP

Descriptions en français ; erreurs en `isError: true`. Un projet archivé refuse
`creer_carte`, `modifier_carte` et `revenir_carte`.

- `creer_carte { titre, html, css?, js?, manifeste?, canevas?, x?, y?, largeur?, hauteur? }` :
  placement comme `ajouter_note` (à droite du contenu sans x ni y), 360×240 par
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

**Réseau**, à deux niveaux (décision de Maître), puis carte par carte. Le mode
effectif d'une carte est celui de son canevas, sinon du canevas parent, et
ainsi de suite ; sinon le réglage `cardNetwork` du projet, sinon celui de
l'application :

| Mode | Effet |
| --- | --- |
| `ask` (défaut) : carte par carte | une carte dont le manifeste demande le réseau attend l'accord de l'humain |
| `all` : toutes les cartes | les cartes du canevas (et de ses sous-canevas qui héritent) ont d'office les origines de leur manifeste ; une marque discrète le rappelle dans la barre du canevas (« Réseau des cartes : libre »), sans fenêtre à fermer |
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

Le mode d'un canevas se règle dans sa barre (« Réseau des cartes » : hérité,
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
: `js`, `html` ou `bibliotheque`, ligne comptée dans ce champ). L'interface les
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

- Barre du canevas : « + Carte » (une carte vide, son éditeur ouvert), le
  choix « Réseau des cartes » du canevas et sa marque.
- La carte : une poignée avec « Carte », le titre, les marques (réseau,
  couleurs propres, erreurs) et les boutons « Code », « Recharger » et ×. Le
  cadre de la carte reçoit la souris : on la déplace par la poignée.
- L'éditeur (CodeMirror 6, licence MIT, embarqué et chargé à la demande) :
  onglets HTML, CSS, JS et Manifeste, « Appliquer » (une seule modification,
  donc une seule version), « Fermer », et l'historique avec « Revenir à cette
  version ». La coloration prend les jetons du thème. Le manifeste est vérifié
  et normalisé par le moteur avant d'être écrit (`POST /api/cartes/manifeste
  { manifeste }` → `{ manifeste }`, ou 400 avec le message de
  `Manifest::lire`) : l'interface ne recopie pas ces règles. « Appliquer »
  écrit chaque texte par différence (`LoroText.update`) : ce qu'un agent a
  changé ailleurs dans le même code reste.
- Les touches Suppr et Retour arrière ne suppriment pas l'élément choisi quand
  le focus est dans un champ, un éditeur de code ou une fenêtre.
- Réglages : « Réseau des cartes » (`cardNetwork`) et « Historique du code des
  cartes » (`cardHistory`) dans la section Sécurité de l'application et dans
  les réglages hérités du projet (pas au niveau de l'agent).

## 12. Consigne des agents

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
locales (manifeste.bibliotheques) : chart.js, d3. Une carte n'a pas le réseau,
sauf origines déclarées dans manifeste.reseau et accordées par l'humain. Quand
une carte a une erreur, tu reçois un message : corrige-la. »

## Tests

| Niveau | Ce qui est vérifié |
| --- | --- |
| Unitaires (`binome-core`, `cartes`, `ops`) | manifeste, origines, remplacements, couleurs en dur, mode réseau hérité des canevas, état du réseau, CSP, page (échappements, lignes), opérations sur une carte |
| Unitaires (`binome-store`) | réglages `cardNetwork` et `cardHistory` à trois niveaux, versions des cartes (ajout, limite, lecture) |
| Unitaires (`binome-server`, `cartes`) | erreurs (nettoyage, description, compte, limite), résumés, une demande de réseau à la fois, 5 questions par minute, l'acteur d'une carte |
| Intégration (`tests/chat/cartes.rs`) | chaque outil MCP avec ses erreurs ; historique et retour ; erreurs et message au créateur ; demande du réseau et approbation ; `modifier` et `demander` d'une carte ; projet archivé ; origine des cartes (page, en-têtes, CSP, billets, hôte, fichiers statiques, rien d'autre) ; vérification d'un manifeste |
| Front (`cartes/pont-carte.ts`, `cartes/pont.ts`, `cartes/droits.ts`, `cartes/garde.ts`) | les deux côtés du pont avec un `postMessage` simulé : appels, réponses, sources refusées, limites, état, thème, erreurs ; droits ; chien de garde |
| Navigateur (`e2e/cartes.spec.ts`) | une carte qui affiche un état partagé modifié par un agent ; une carte qui tente `fetch` vers l'API et lit `parent.document`, et échoue ; une carte qui boucle est figée et se recharge ; l'éditeur et le retour à une version |

## Ce qui reste

- Bus d'événements (4b), fichiers liés et plein écran (4c), `binome.flux`
  (chantier 11), modèles de cartes, KaTeX et Three.js (chantier 13).
- Limites connues de l'isolement : la CSP ne couvre pas WebRTC
  (`RTCPeerConnection`) ni la navigation du cadre de la carte vers une autre
  adresse ; une carte malveillante pourrait y faire sortir ce qu'elle a lu
  (son état, les éléments de son manifeste). Le chien de garde suppose
  l'isolement des sites de Chromium (le défaut sur ordinateur) ; sans lui, une
  boucle fige aussi l'interface.
- La carte de validation reste dans le fil (pas encore un élément du canevas).
- Rust et WebAssembly : tout le calcul des cartes est en Rust dans le moteur
  (manifeste, origines, remplacements, couleurs en dur, droits, CSP, page) ;
  l'interface n'en garde qu'un miroir de quelques lignes (le mode réseau d'un
  canevas, pour sa barre). Rien ne tourne encore en WebAssembly dans la page :
  il faudrait la cible `wasm32-unknown-unknown` et `wasm-bindgen` dans la
  chaîne de construction et la CI, pour un gain nul sur ces calculs. Ce sera
  utile pour des cartes dont le code est du Rust compilé (rendu 3D,
  simulations) : une bibliothèque locale de plus, servie comme Chart.js.
- Un changement du réglage `cardNetwork` du projet ou de l'application compte
  au prochain chargement d'une carte (celui d'un canevas la recharge tout de
  suite).
