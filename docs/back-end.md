# Le back-end d'une carte, ses tunnels et ses documents

Une carte a un front-end, sa page ([cartes.md](cartes.md)), et peut avoir un
back-end : un programme à elle, dans son propre conteneur. Les deux parlent avec
les mêmes mots, et rien ne dit à une autre carte lequel lui répond.

## 1. Le manifeste

```json
{
  "backend": {
    "langage": "python",
    "vie": "vue",
    "reseau": false,
    "projet": "aucun",
    "machine": "auto"
  },
  "tunnels": { "ecran": "complet", "projet/son": "direct" }
}
```

| Clé de `backend` | Valeurs | Absente |
| --- | --- | --- |
| `langage` | `python`, `javascript` : le code est le champ `backend` de la carte | exigée, sauf avec `image` |
| `image`, `commande` | une image de conteneur et son programme, sans code dans la carte | aucune |
| `vie` | `vue`, `ouverte`, `toujours` | `vue` |
| `reseau` | `true` : le réseau filtré du projet, avec l'accord `network` | `false` : aucun réseau |
| `projet` | `lire`, `ecrire` : le dossier du projet sur `/projet`, avec l'accord de l'humain | `aucun` |
| `machine` | comme dans une [demande de conteneur](machines.md) | `auto` |

`vie` dit quand le conteneur tourne : `vue`, quand une page ou un appel s'en sert
et jusqu'à deux minutes après ; `ouverte`, tant que le projet est ouvert ;
`toujours`, même projet fermé, avec l'accord de l'humain.

## 2. La prise

Le moteur prépare un dossier par conteneur, monté **en lecture seule** sur
`/run/carte`. Il y **écoute**, le conteneur s'y **connecte** : celui-ci ne peut ni
effacer une socket, ni poser un lien à sa place.

| Socket | Rôle | Connexions |
| --- | --- | --- |
| `carte.sock` | les messages (§ 3) | une seule |
| `tunnel-<nom>.sock` | un tunnel du manifeste (§ 4) ; `/` s'écrit `-` | une seule |
| `documents.sock` | les octets des documents (§ 5) | une par document |

Le conteneur n'a aucun droit (`--cap-drop=ALL`, `no-new-privileges`), sa racine
est en lecture seule, `/tmp` est en mémoire. `/donnees` est à la carte et reste
d'un lancement à l'autre.

Ce que le conteneur envoie est une donnée d'une carte, jamais un ordre : les
droits sont ceux du manifeste, vérifiés par le moteur.

## 3. Les messages

`carte.sock` porte du JSON, un objet par ligne, 1 Mio au plus. Ce sont les
messages du pont ([cartes.md](cartes.md) § 4), dans les deux sens :

- le back-end appelle : `{ "n": 1, "op": "bus.emettre", "args": { … } }`, le
  moteur répond `{ "n": 1, "ok": true, "valeur": … }` ou
  `{ "n": 1, "ok": false, "erreur": "…" }` ;
- le moteur appelle de même : `{ "n": 1, "op": "appel", "args": { "nom": "…",
  "donnees": … } }`, le back-end répond. `n` est propre à chaque sens ;
- les événements n'ont pas de réponse : `{ "evenement": "bus", "bus": … }`,
  `{ "evenement": "etat", "etat": … }`.

La page appelle son back-end par `binome.backend.appeler(nom, donnees?, { delai }?)`.
Dans le back-end, `binome.repondre_a(nom, f)` (Python) ou `binome.repondreA(nom, f)`
(JavaScript) reçoit l'appel.

## 4. Les tunnels

`binome.tunnel(nom)` rend un canal d'octets, le même des deux côtés : `envoyer`,
`surMessage`, `surOuverture`, `surFermeture`, `fermer`. Un nom sans préfixe relie
le front-end d'une carte à son back-end ; `projet/…` et `canevas/…` relient aussi
les autres cartes qui déclarent ce nom, avec les portées du bus.

- Sur la socket : des messages, chacun précédé de sa longueur (`u32` gros-boutiste,
  16 Mio au plus). La connexion est le tunnel : la fermer le ferme.
- Entre la page et le moteur : un WebSocket, une trame binaire par message.
- `complet` : rien ne se perd ; un lecteur lent fait attendre l'émetteur, et le
  moteur ne garde que peu de messages.
- `direct` : l'émetteur n'attend jamais ; un lecteur en retard ne reçoit que le
  dernier message. Pour des images entières ou des mesures, pas pour une vidéo
  dont chaque image dépend de la précédente : [Hublot](hublot.md) prend `complet`
  et règle lui-même son débit.

Un tunnel coupé prévient les deux bouts, puis se rouvre quand le back-end est
revenu. Rien n'est rejoué.

## 5. Les documents

Un gros contenu (tableur, PDF, image, son) ne passe pas dans un message. Il se
dépose, et le message porte sa référence, de type d'échange `document` :

```json
{ "document": "<sha-256>", "nom": "mesures.csv", "type": "text/csv", "taille": 48210 }
```

Toute carte peut s'en servir, sans droit à demander : elle ne lit que ce dont
elle a la référence, dans son projet.

**Dans la page** :

- `binome.documents.deposer(contenu, { nom, type })` rend la référence. Le
  contenu est un texte, un `Blob`, un `File`, un `ArrayBuffer` ou un tableau
  d'octets ; un `File` donne son nom et son type ;
- `binome.documents.lire(reference)` rend les octets (`ArrayBuffer`) ;
- `binome.documents.url(reference)` rend une adresse pour `<img>`, `<audio>` ou
  `<video>`, avec lecture par morceaux.

**Dans le back-end**, sur `documents.sock`, une connexion par échange : une
ligne JSON, puis les octets s'il y en a.

| Demande | Réponse |
| --- | --- |
| `{ "op": "deposer", "nom", "type", "taille" }`, puis `taille` octets | la référence |
| `{ "op": "lire", "document" }` | `{ "document", "taille" }`, puis `taille` octets |

Un refus est une ligne `{ "erreur": "…" }`. Pour un dépôt, elle arrive après les
octets annoncés : un programme qui écrit tout avant de lire n'est pas coupé.

Deux petites bibliothèques sans dépendance le font
(`crates/binome-server/src/cartes/sdk/`) :

| Python (`documents.py`) | JavaScript (`documents.mjs`) |
| --- | --- |
| `deposer(contenu, nom, type)` | `deposer(contenu, { nom, type })` |
| `deposer_fichier(chemin, nom, type)` | `deposerFichier(chemin, { nom, type })` |
| `lire(reference)` | `lire(reference)` |
| `lire_dans(reference, chemin)` | `lireDans(reference, chemin)` |

**Pour les agents**, `lire_document` rend le nom, la taille et un extrait de
4 000 octets, ou copie le document dans le dossier des fichiers déposés ;
`deposer_document` dépose un fichier du projet ou un texte. Le contenu entier
n'entre jamais dans leur contexte.

**Où il va** : `<projet>/pieces/<sha-256>`, écrit au fil de l'eau à côté puis mis
en place d'un coup. Deux dépôts du même contenu n'en gardent qu'un.

| Borne | Valeur |
| --- | --- |
| Un document | 512 Mio |
| Tous ceux d'un projet | 2 Gio |
| Dépôts à la fois, par projet | 8, les autres attendent |
| Échanges à la fois, par conteneur | 16 |
| Silence | 60 s, puis l'échange est abandonné |

**Ce qui s'efface** : un document que rien ne cite plus, un jour après son
dépôt, à l'ouverture du projet ; après 10 minutes si le projet est plein. Le
citent : l'état ou les versions d'une carte, un document ou un flux du projet,
un message d'une conversation, les messages que le bus garde. La mémoire propre
d'un back-end (`/donnees`) ne compte pas : Binome ne la lit pas. Un back-end qui
veut garder un document met sa référence dans l'état de la carte, ou copie les
octets chez lui. Entretien montre leur place et les nettoie
([entretien.md](entretien.md) § 1). Les documents cités partent avec le projet
exporté ([partage.md](partage.md)).

**L'adresse** : `/d/{jeton}/{document}/{nom}?type=` sur l'origine des cartes. Le
jeton est celui des fichiers de la carte et ne vaut que pour son projet. Un
document ne s'exécute jamais : tout texte, HTML compris, est servi comme du
texte brut ; ce qui n'est ni texte, ni image, ni son, ni vidéo, ni PDF, comme
des octets ; et la page qu'on en ouvrirait n'a droit à rien. Un SVG s'affiche
dans `<img>`, où ses scripts ne tournent pas.

## 6. Un arrêt net

Un conteneur peut s'arrêter sans prévenir. Ce qui doit survivre s'écrit au fur et
à mesure, dans l'état de la carte ou dans `/donnees`. Un appel en cours échoue et
n'est jamais rejoué.
