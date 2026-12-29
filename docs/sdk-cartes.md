# Écrire une carte sans agent (chantier 19)

Une carte est une petite page HTML, CSS et JavaScript posée sur le canevas. Un
agent peut l'écrire ([cartes.md](cartes.md)) ; cette page est pour qui préfère
son propre éditeur.

## 1. Trois commandes

```
binome carte nouvelle ma-carte     prépare un dossier avec une carte toute simple
binome carte essayer ma-carte      la montre dans le navigateur, et la suit
binome carte emballer ma-carte     écrit ma-carte.binome.json, à partager
```

`essayer` ouvre un Binome à part : un projet neuf dans un dossier temporaire,
aucun agent cherché, ni tes projets ni tes secrets. À chaque enregistrement
d'un fichier du dossier, la carte se met à jour (une demi-seconde). Une faute
dans `modele.json` est dite dans le terminal et sur le banc d'essai ; la carte
reste comme elle était. L'état, lui, est gardé d'une version à l'autre.
`Ctrl+C` arrête et efface tout. Options : `--port-essai` (7080 par défaut, les
cartes prennent le port suivant), `--sans-navigateur`.

À côté de la carte, le **banc d'essai** joue les autres cartes : il émet les
sujets que la tienne écoute, lui pose des questions, montre ce qu'elle publie
et répond à ses questions.

`emballer` fait un fichier de partage ([partage.md](partage.md)) : dans la
bibliothèque de modèles, « Ouvrir un fichier partagé… ». `--sortie` change son
nom.

## 2. Le dossier

| Fichier | Contenu |
| --- | --- |
| `modele.json` | nom, description, taille, réglages et droits (ci-dessous) |
| `carte.html`, `carte.css`, `carte.js` | le code ; un fichier absent vaut vide |
| `carte.rs` | facultatif : un module Rust, compilé par Binome ([rust.md](rust.md)) |
| `binome.d.ts` | les types du pont : complétion et vérification dans l'éditeur |

`modele.json` a les champs d'un modèle ([modeles.md](modeles.md)) : `id`
(minuscules, chiffres, tirets), `nom`, `version`, `description`, `aide` (dite
aux agents : comment lire et écrire l'état), `largeur`, `hauteur`,
`parametres` (les réglages montrés à l'humain) et `manifeste` (ce que la carte
a le droit de faire).

Les droits du manifeste les plus courants :

| Clé | Exemple | Permet |
| --- | --- | --- |
| `publie`, `ecoute` | `["mesure/tension"]`, ou `{ "mesure/tension": { "type": "number" } }` avec un schéma | le bus |
| `fichiers`, `fichiersEcrits` | `["**/*.csv"]` | lire, écrire des fichiers du projet (à l'essai : ceux du dossier de la carte) |
| `reseau` | `["https://api.exemple.fr"]` | appeler ces adresses, une fois l'accord de l'humain donné |
| `bibliotheques` | `["chart.js"]` | les bibliothèques livrées ([cartes.md](cartes.md) § 3) |
| `lit`, `modifie` | `["{{note}}"]` | un élément du canevas |
| `tunnels` | `{ "projet/son": "direct" }` | des octets en continu, `complet` ou `direct` ([back-end.md](back-end.md) § 4) |
| `flux` | `["Vérifier"]` | lancer un flux |
| `memoire` | `true` | retenir une note dans la mémoire du projet |
| `textes` | `{ "en": { "Ajouter": "Add" } }` | parler une autre langue (§ 4) |

`{{nom}}` y prend la valeur du paramètre `nom`.

## 3. Le pont `binome`

Tout passe par l'objet `binome`, présent dès la première ligne de `carte.js`.
Les types complets et commentés sont dans `binome.d.ts`, et sous l'onglet
« Aide » de l'éditeur de code d'une carte.

| Fonction | À quoi elle sert |
| --- | --- |
| `binome.carte` | l'id et le titre de la carte |
| `binome.langue`, `binome.region` | « fr » ou « en », et la région (`en-GB`) pour les nombres et les dates |
| `binome.texte(texte, valeurs)`, `binome.accord(n, un, plusieurs)` | un texte dans la langue de Binome (§ 4) |
| `binome.etat` | `lire`, `ecrire`, `surChangement` : ce que la carte retient, partagé en direct |
| `binome.parametres.lire(nom)` | un réglage de la carte |
| `binome.reglages()` | ouvre ces réglages |
| `binome.emettre`, `binome.ecouter`, `binome.historique` | un événement vers les autres cartes, et les leurs |
| `binome.canal(sujet)` | une valeur partagée, comme un curseur |
| `binome.appeler`, `binome.repondre` | une question à une autre carte, et sa réponse |
| `binome.tunnel(nom)` | un canal d'octets vers le back-end ou d'autres cartes : `envoyer`, `surMessage`, `surOuverture`, `surFermeture`, `fermer` |
| `binome.fichiers` | `lire`, `url`, `lister`, `surChangement`, `ecrire` |
| `binome.documents` | `deposer`, `lire`, `url` : un gros contenu à passer à une autre carte ([back-end.md](back-end.md) § 5) |
| `binome.canevas` | `lire`, `modifier` un élément du canevas |
| `binome.demander(question, agent)` | un message à un agent |
| `binome.flux.lancer(nom, entree)` | un flux et son résultat |
| `binome.backend.appeler(nom, donnees, { delai })` | une fonction du back-end de la carte : son programme Python ou JavaScript, dans un conteneur ([back-end.md](back-end.md)) |
| `binome.rust()` | les fonctions du module Rust de la carte ([rust.md](rust.md)) |
| `binome.plugin` | `null`, ou `{ nom, adresse(chemin) }` : l'adresse d'un fichier de `fichiers/` du plugin de la carte ([plugins.md](plugins.md)) |
| `binome.memoire.retenir({ titre, texte, id })` | une note de la mémoire du projet, ou celle de cet `id` corrigée ; rend `{ id }` |
| `binome.theme` | `nom`, `sombre`, `couleur(jeton)`, `surChangement` |
| `binome.taille(largeur, hauteur)` | la taille de la carte |
| `binome.travail(enCours)` | dit qu'un travail n'est pas enregistré : rien ne le perd sans demander |

Une carte type : lire l'état, le montrer, le remontrer à chaque changement.

```js
const montrer = () => (sortie.textContent = binome.etat.lire("valeur") ?? 0);
binome.etat.surChangement(montrer);
montrer();
bouton.onclick = () => binome.etat.ecrire("valeur", (binome.etat.lire("valeur") ?? 0) + 1);
```

## 4. Parler plusieurs langues

Une carte s'écrit dans une langue, la tienne, et marche ainsi partout. Pour
qu'elle en parle d'autres, ajoute ses textes traduits au manifeste ; la clé est
le texte écrit dans la carte :

```json
"textes": {
  "en": {
    "Ajouter": "Add",
    "Pièce {n}": "Part {n}",
    "{n} pièce": { "one": "{n} part", "other": "{n} parts" }
  }
}
```

- Les textes de `carte.html` et ses attributs `title`, `aria-label` et
  `placeholder` se traduisent seuls, avant que `carte.js` démarre.
- Dans `carte.js` : `binome.texte("Pièce {n}", { n })`, et
  `binome.accord(n, "{n} pièce", "{n} pièces")`, qui choisit la forme et écrit
  le nombre. Une phrase entière par texte, jamais des morceaux collés.
- Nombres et dates : `x.toLocaleString(binome.region)`.
- Sans traduction, le texte reste celui de la carte. Changer la langue de
  Binome recharge la carte.
- Au plus 20 langues, 500 textes chacune, 128 Kio en tout. Une langue est deux
  ou trois lettres (`en`, `de`) ; une traduction ne prend que les `{noms}` de sa
  clé.
- Ne se traduisent pas : les noms des paramètres, les valeurs des choix, les
  sujets et les clés de l'état.

## 5. Ce qu'il faut savoir

- Les couleurs viennent du thème : `var(--text)`, `var(--accent-surface)`… Une
  couleur écrite en dur est signalée sur la carte.
- La carte est isolée : ni cookie, ni stockage du navigateur, ni réseau sans
  accord, ni accès à l'interface. Ce qu'elle retient va dans `binome.etat`.
- Une promesse refusée porte un message dans la langue de Binome, prêt à montrer.
- 50 appels par seconde et 64 Kio par valeur, au plus ; une carte qui ne répond
  plus pendant 5 secondes est figée.
- À l'essai, il n'y a pas d'agent : `binome.demander` est refusé, et une carte
  liée à un élément du canevas demande d'y poser cet élément.
- Un fichier de partage ne contient que le modèle : ni l'état, ni les fichiers
  lus par la carte.

## Tests

`crates/binome-server/src/atelier/` (gabarit, fautes du dossier, suivi, banc),
`crates/binome/tests/carte.rs` (les trois commandes),
`web/src/cartes/sdk/sdk.test.ts` (types et documentation égaux au pont),
`web/e2e/atelier.spec.ts` (gabarit et banc dans le navigateur, onglet Aide).
