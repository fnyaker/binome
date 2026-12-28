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

`binome.tunnel(nom)` rend un canal d'octets, le même des deux côtés :

| | Rôle |
| --- | --- |
| `envoyer(octets)` | un message, 16 Mio au plus. La promesse est tenue quand il est parti, et rejetée si le tunnel n'est pas ouvert ; en Python, l'appel attend, ou lève `ConnectionError` |
| `surMessage` | une fonction à poser : elle reçoit les octets d'un message (`Uint8Array`, `bytes`) |
| `surOuverture`, `surFermeture` | des fonctions à poser : quelqu'un est en face, la première fois ou de nouveau ; il n'y a plus personne |
| `fermer()` | ferme pour de bon, sans appeler `surFermeture` |

Ces fonctions se posent aussitôt le tunnel créé : un message arrivé avant est
perdu. En Python, elles se donnent à la création :
`binome.tunnel("ecran", sur_message=f, sur_ouverture=g, sur_fermeture=h)`. Dans un
back-end, « ouvert » veut dire relié au moteur : rien ne lui dit si une page
regarde.

**Qui est relié.** Un nom sans préfixe relie le front-end d'une carte à son
back-end ; `projet/…` et `canevas/…` relient aussi les autres cartes du projet ou
du canevas qui déclarent ce nom. Ce qu'un bout envoie va à tous ceux d'en face :
un back-end parle à toutes les pages ouvertes de sa carte, une page à son
back-end et aux autres cartes, jamais à un autre onglet de la même carte. Ce qui
est envoyé quand il n'y a personne en face est perdu.

**Les noms** : des lettres sans accent, des chiffres et `-`, `_`, `.`, `/` ; 60
caractères et 20 tunnels au plus. Deux noms qui donneraient la même socket
(`a/b` et `a-b`) sont refusés.

**Les modes** :

- `complet` : rien ne se perd ; un lecteur lent fait attendre l'émetteur, et le
  moteur ne garde pour lui que 2 Mio, ou un seul message plus gros ;
- `direct` : l'émetteur n'attend jamais ; un lecteur en retard ne reçoit que le
  dernier message. Pour des images entières ou des mesures, pas pour une vidéo
  dont chaque image dépend de la précédente : [Hublot](hublot.md) prend `complet`
  et règle lui-même son débit ;
- entre deux cartes, il suffit que l'une déclare `direct` pour que ce soit
  `direct` entre elles.

Une page qui ne lit plus rien pendant 15 secondes (onglet gelé, téléphone en
veille), et le temps de recevoir ce qui est en route à 32 Kio par seconde, est
coupée pour ne pas retenir les autres. Elle se relie à son réveil.

**Une coupure** prévient les deux bouts, après ce qui leur était déjà destiné.
Le tunnel se rouvre tout seul, sans rien rejouer. Un manifeste qui change, une
carte déplacée ou supprimée ferment les tunnels qu'elle n'a plus.

**Sur la socket** : des messages, chacun précédé de sa longueur (`u32`
gros-boutiste, 16 Mio au plus ; au-delà, le moteur ferme la connexion sans lire
la suite et le range dans les erreurs de la carte). La connexion est le tunnel :
la fermer le ferme. Une seconde connexion est fermée aussitôt.

**Entre la page et le moteur** : un WebSocket par tunnel ouvert,
`GET /api/projects/{id}/cartes/{carte}/tunnels?nom=…`, une trame binaire par
message. Les trames de texte sont du JSON : `{"mode":"complet"}` d'abord, puis
`{"ouvert":true}` ou `{"ouvert":false}`, et `{"lus":n}` dans les deux sens. Un
navigateur prend tout ce qu'on lui envoie : c'est `lus`, dit une fois que la
fonction de la carte a rendu la main, qui retient l'émetteur.

`cartes/sdk/tunnel.py` et `tunnel.mjs` sont le côté back-end, sans dépendance ;
`BINOME_CARTE` y remplace `/run/carte`, pour essayer hors conteneur.
Un exemple entier, une courbe calculée en Python et dessinée dans la page, est
dans `web/e2e/exemples/tunnel`. `essayer_carte` dit ce qui est passé dans chaque
tunnel, ou pourquoi il n'a pas servi.

**Mesuré** sur une même machine, moteur non optimisé, avec le bureau de Hublot
dans une vraie carte (1280 × 800) : de la touche à l'image reçue, 7,7 ms à
travers le tunnel, contre 6,2 ms la socket tenue directement. Un message de 100
octets fait l'aller-retour de la page au back-end en 1,3 ms, un de 50 Ko en 2,2 ms
et un de 1 Mo en 28 ms.

## 5. Les documents

Un gros contenu (tableur, PDF, image, son) ne passe pas dans un message. Il se
dépose, et le message porte sa référence, de type d'échange `document` :

```json
{ "document": "<sha-256>", "nom": "mesures.csv", "type": "text/csv", "taille": 48210 }
```

`binome.documents.deposer(contenu, { nom, type })` rend la référence,
`binome.documents.lire(reference)` les octets, `binome.documents.url(reference)`
une adresse pour `<img>` ou `<video>`, dans la page seulement.

Sur `documents.sock`, une connexion par échange : une ligne JSON
(`{ "op": "deposer", "nom", "type", "taille" }` ou `{ "op": "lire", "document" }`),
puis les octets ; la réponse est une ligne JSON (la référence, ou
`{ "erreur": "…" }`), suivie des octets pour une lecture.

## 6. Un arrêt net

Un conteneur peut s'arrêter sans prévenir. Ce qui doit survivre s'écrit au fur et
à mesure, dans l'état de la carte ou dans `/donnees`. Un appel en cours échoue et
n'est jamais rejoué.

## Tests

`crates/binome-core/src/cartes/tunnels.rs` (noms, modes, portées),
`crates/binome-server/src/cartes/tunnels/` (le relais avec de vraies pages, de
vraies sockets et les deux SDK), `web/src/cartes/tunnels.test.ts` et
`tunnel-carte.test.ts` (l'interface et la carte), `web/e2e/tunnels.spec.ts` (deux
cartes dans le navigateur).
