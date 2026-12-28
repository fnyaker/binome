# Échanges entre cartes

La façon standard de faire communiquer des cartes en temps réel. Un agent n'a
pas à inventer de protocole : il lit `guide_echanges`, prend l'une des
façons ci-dessous, puis essaie l'échange avec `essayer_carte`
([cartes.md](cartes.md) § 5). Le transport est le bus d'événements
([cartes.md](cartes.md) § 12) : portées, droits du manifeste, débit et
dernières valeurs sont les siens.

Le texte que lisent les agents est `crates/binome-core/src/bus/guide.md` ; les
types sont dans `crates/binome-core/src/bus/echanges.json`. Il n'y a rien
d'autre à changer pour ajouter un type ou préciser une règle.

## 1. Quelle façon choisir

| Besoin | Façon |
| --- | --- |
| Un modèle le fait déjà | ses paramètres de sujet, sans code ([modeles.md](modeles.md)) |
| Une valeur que plusieurs cartes montrent ou changent | `binome.canal` |
| Quelque chose qui arrive : mesure, clic, fin de calcul | `binome.emettre`, `binome.ecouter`, `binome.historique` |
| Demander à une autre carte et attendre sa réponse | `binome.appeler`, `binome.repondre` |
| Faire faire plusieurs étapes, avec un agent, un script ou l'accord de l'humain | `binome.flux.lancer` ([flux.md](flux.md) § 8) |
| Des octets en continu : son, image, mesures rapides | `binome.tunnel` ([back-end.md](back-end.md) § 4) |
| L'état d'une seule carte | `binome.etat` |

## 2. Un canal

```js
const seuil = binome.canal("projet/seuil");
seuil.surChangement((d) => { champ.value = d.valeur; });
champ.oninput = () => seuil.ecrire({ valeur: Number(champ.value) });
```

| Fonction | Rôle |
| --- | --- |
| `lire()` | la dernière valeur vue ou écrite (`undefined` : aucune) |
| `ecrire(donnees)` | montre et publie la valeur ; promesse |
| `surChangement(f)` | `f(donnees, evenement)` avec la valeur du moment, puis celles des autres cartes ; rend de quoi se désabonner |
| `fermer()` | n'écoute plus |

Ce que le canal règle pour la carte (`web/src/cartes/canal.ts`) :

- **le débit** : écrite à chaque mouvement d'un curseur, seule la dernière
  valeur part, une fois toutes les 40 ms au plus ; si le moteur dit « Trop
  d'événements », il réessaie une seconde plus tard avec la valeur du moment ;
- **la fermeture** : une valeur qui attend son tour est confiée à l'interface,
  qui l'envoie si la carte se ferme avant (signal `garder`) ;
- **l'écho** : sa propre écriture ne lui revient pas, donc pas de boucle ;
- **l'accord** : deux cartes qui écrivent en même temps finissent sur la même
  valeur, la dernière que le moteur a rangée ;
- **l'ouverture** : une carte ouverte après coup reçoit la dernière valeur.

## 3. Une question et sa réponse

```js
binome.repondre("projet/calcul", async (d) => ({ valeur: d.a + d.b }));
const r = await binome.appeler("projet/calcul", { a: 1, b: 2 }, { delai: 5000 });
```

La question est un événement (`appel: true`) qui ne devient pas la dernière
valeur du sujet et que `ecouter` ne reçoit pas. La première réponse compte. Le
délai va de 100 ms à 60 s, 10 s par défaut. Une carte ne se répond pas à
elle-même. Une erreur dans la fonction de `repondre` rejette la promesse de
celle qui demande, avec son message. Personne ne répond : la promesse est
rejetée (504), sans compter comme une erreur de la carte.

La carte qui répond doit être affichée quelque part : son code vit dans la page.

Un agent pose la même question avec `appeler_carte { sujet, donnees?, portee?,
delai? }`.

## 4. Les types

Un sujet se déclare avec un type, à la place d'un schéma :

```json
{ "publie": { "projet/seuil": "valeur" }, "ecoute": { "projet/seuil": "valeur" } }
```

| Type | Donnée |
| --- | --- |
| `valeur` | une valeur seule : curseur, bouton, capteur, réglage : `{"valeur": 21.5, "nom": "Température", "unite": "°C"}` |
| `mesures` | un point d'un flux continu, une valeur par série ; t en millisecondes depuis 1970 : `{"valeurs": {"tension": 3.31, "courant": 0.12}, "t": 1766311200123}` |
| `table` | des lignes entières, remplacées à chaque envoi : brochage, cotes, nomenclature, résultats : `{"colonnes": ["Broche", "Signal"], "lignes": [{"Broche": "PA4", "Signal": "CS"}]}` |
| `selection` | ce que l'humain a choisi, à montrer partout ; ids vide : plus rien : `{"ids": ["R12", "C3"], "sorte": "composant"}` |
| `fichier` | un fichier à ouvrir ou à montrer, à une ligne ou une page : `{"chemin": "src/main.rs", "ligne": 10, "fin": 24}` |
| `document` | un gros contenu déposé (tableur, PDF, image, son), par sa référence ; `binome.documents` le dépose et le lit ([back-end.md](back-end.md) § 5) : `{"document": "<sha-256>", "nom": "mesures.csv", "type": "text/csv", "taille": 48210}` |
| `texte` | un texte entier ; format : texte, markdown, mermaid, json… : `{"texte": "flowchart LR\n  A --> B", "format": "mermaid"}` |
| `avancement` | où en est un travail long ; progression de 0 à 1 : `{"nom": "Compilation", "etat": "en-cours", "progression": 0.4}` |

Une donnée peut porter d'autres clés que celles du type. Un schéma JSON reste
possible pour ce qu'aucun type ne décrit.

## 5. Les sujets

`projet/<nom>` atteint les cartes de tous les canevas, sans donner de portée ;
tout autre nom, celles du canevas de la carte. Deux sujets sont communs à tout
le projet :

- `projet/selection` (type `selection`) : l'élément choisi. Un composant
  choisi dans une carte se montre dans toutes celles qui le connaissent ;
- `projet/fichier` (type `fichier`) : le fichier à ouvrir.

Les réglages d'une carte montrent ses échanges : chaque sujet, son type, et les
cartes à qui elle est reliée. Les paramètres de sujet d'un modèle proposent
ceux du projet.

Un flux de travail se sert des mêmes sujets et des mêmes types : son étape
« Prévenir les cartes » envoie un événement, et son déclencheur « événement » en attend un
([flux.md](flux.md) § 4).

## 6. Outils des agents

- `guide_echanges {}` : le guide, les types, et les sujets déjà utilisés dans le
  projet ;
- `appeler_carte` : une question à une carte ;
- `publier_evenement`, `lire_evenements`, `lister_sujets` : voir
  [cartes.md](cartes.md) § 12 ;
- `lire_document`, `deposer_document` : un gros contenu, sans qu'il entre dans
  leur contexte ([back-end.md](back-end.md) § 5) ;
- `essayer_carte` : l'échange pour de vrai, voir [cartes.md](cartes.md) § 5.

## Tests

`binome-core` (`bus::echanges`, types et guide), `tests/chat/bus.rs` (questions,
historique, portée), `web/src/cartes/canal.test.ts`, `pont-carte.test.ts` et
`echanges.test.ts`, et `web/e2e/echanges.spec.ts` dans un vrai navigateur.
