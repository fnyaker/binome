# WordCraft, GridCraft, DeckCraft et PhotoCraft dans une carte

Quatre plugins de Binome ([docs/plugins.md](../../docs/plugins.md)), un par
logiciel de la suite ArtCraft : un document, un classeur, une présentation ou une
image du projet s'ouvre, se modifie et s'enregistre dans une carte. **Essais non
officiels**, sans lien avec leurs auteurs (voir `commun/AVIS.md`).

| Chemin | Contenu |
| --- | --- |
| `commun/` | la carte, la même pour tous : `logique.js` (sans page, testée), `pont.js` (parler au logiciel), `carte.{html,css,js}`, ses textes en anglais (`en.json`), et l'avis |
| `photocraft/pont.js` | celui de PhotoCraft, qui n'offre rien à la page qui le porte |
| `<appli>/appli.json` | ce qui change : noms, formats, mémoire annoncée, commit des sources |
| `<appli>/paquet/` | le gabarit du paquet : `plugin.json` et le modèle de carte |
| `compiler.sh`, `emballer.sh` | des sources au build, du build au `.binome-plugin` |
| `licences.mjs` | les licences du logiciel et de tout ce qu'il embarque, prises dans ses sources |
| `suivre.mjs`, `cataloguer.mjs`, `publier.sh` | quelle version sortir, ce que le catalogue en dit, la publication |

Les builds et les paquets (16 à 70 Mo) ne vont pas dans le dépôt.

```sh
./compiler.sh gridcraft /tmp/sources /tmp/build/gridcraft     # un quart d'heure
./emballer.sh gridcraft /tmp/build/gridcraft /tmp/gridcraft.binome-plugin
```

`emballer.sh` retire les sections de débogage du WebAssembly et rend, à build
égal, un fichier identique à l'octet près. `compiler.sh` installe dans son dossier
de travail le `wasm-bindgen` que l'appli demande.

## La publication

`.github/workflows/plugins.yml` passe chaque jour, à la demande, et quand `main`
change ce dossier :

1. **Suivre** : la dernière étiquette stable `vX.Y.Z` de chaque logiciel (jamais
   une « nightly »), comparée au catalogue publié.
2. **Construire** ce qui manque : compiler, emballer, puis ouvrir, modifier et
   enregistrer un vrai fichier dans Binome. Un essai raté : rien ne sort pour
   cette appli, l'ancienne reste, et le passage est en rouge.
3. **Publier** dans la release `plugins` du dépôt : les paquets, puis
   `catalogue.json`. Elle est marquée « prerelease » : Binome ne la prend pas
   pour une version de lui-même.

Le nom d'un paquet porte sa version, le commit de ses sources et l'empreinte de
la recette (ce dossier, sans les essais ni ce qui publie) : le même nom, le même
contenu, qui ne change plus. Changer la carte refait donc les paquets, à la même
version. Les anciens restent téléchargeables.

Le job qui compile exécute du code des auteurs du logiciel : il ne peut que lire
le dépôt. Celui qui publie n'en exécute pas, et refait le paquet avec les scripts
de `main` : un build ne peut changer ni les droits de la carte, ni son code.

**Rester à une version** (la dernière est mauvaise) : `"fixe": "0.20.0"` dans
`appli.json`. Le catalogue l'annonce de nouveau, pour ceux qui installent ensuite.

**À savoir**

- Personne ne relit une nouvelle version avant sa sortie : seul l'essai la juge,
  et c'est le bac à sable de la carte qui la contient.
- Rien n'est signé : la confiance tient à https et au dépôt GitHub.
- Une licence nouvelle, hors de la liste de `licences.mjs`, arrête la
  construction : la lire, puis l'ajouter.
- GitHub suspend les passages quotidiens d'un dépôt sans activité pendant 60 jours.

## La carte

- Rien ne se charge avant le clic sur « Ouvrir ». « Fermer le logiciel »
  recharge la page de la carte : la mémoire est rendue.
- Elle ne lit et n'écrit que le fichier de son réglage. Choisi par l'humain, il
  s'enregistre sans rien demander ; sinon, l'accord « card » vaut ici aussi.
- Un fichier changé sur le disque : « Recharger » ou « Garder ma version ».
  Enregistrer par-dessus un changement l'emporte, et la carte le dit.
- « Enregistrer sous » et les exports ne sont pas encore possibles : elle le dit.
- Un travail pas enregistré (`binome.travail`) : Binome ne recharge plus la carte
  seul, et demande avant de quitter le canevas, le projet ou la page.

Limite de GridCraft : la première touche ouvre la saisie d'une cellule, et ce
qui est tapé avant l'image suivante est perdu. Cela se voit quand l'affichage est
très lent (sans carte graphique, machine chargée) ; `essai-reel.mjs` attend donc
après cette touche.

## PhotoCraft

- Ouvrir passe par un fichier déposé, enregistrer par ses téléchargements, que la
  carte prend au passage. Une version qui changerait cela échoue à l'essai réel, et
  ne sort pas.
- « Enregistrer » (ou Ctrl+S) écrit l'image à plat à sa place, dans son format, et
  ses calques à côté dans `<image>.psd` dès qu'elle en a. La carte propose ensuite de
  rouvrir avec eux. Un .psd s'enregistre lui-même.
- Un JPEG ou un WebP est réécrit par le navigateur (qualité 92, sRVB) : ses
  métadonnées et son profil de couleurs sont perdus. 64 Mio au plus par fichier.
- Le .psd ne suit pas une image changée ailleurs, par un agent par exemple.
- « Modifié » se devine : un geste dans le logiciel depuis le dernier
  enregistrement, même un simple zoom sur une image déjà modifiée, suffit.
- Les agents le pilotent aussi, sans fenêtre : `photocraft-cli` (`outil` dans
  `appli.json`) est joint au paquet, et `mcp.json` leur donne ses outils MCP
  (ouvrir, calques, 500 commandes, aperçu, PNG ou PSD), limités au dossier du projet.
  Processeurs x86_64 seulement ; compilé avec musl, il ne dépend pas du système du
  conteneur. Ils tournent dans le conteneur de l'agent, pas dans
  la carte : l'humain et l'agent s'échangent le fichier.

## Tests

```sh
node --test plugins/artcraft/tests/*.test.mjs          # la logique, l'emballage, les licences, la publication
node plugins/artcraft/tests/exemple.mjs <appli> <fichier>    # un petit document d'essai
node plugins/artcraft/tests/essai-reel.mjs <appli> <paquet> <fichier> <captures>   # dans le vrai Binome
```
