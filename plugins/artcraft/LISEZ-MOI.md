# WordCraft, GridCraft et DeckCraft dans une carte

Trois plugins de Binome ([docs/plugins.md](../../docs/plugins.md)), un par
logiciel de la suite ArtCraft : un document, un classeur ou une présentation du
projet s'ouvre, se modifie et s'enregistre dans une carte. **Essais non
officiels**, sans lien avec leurs auteurs (voir `commun/AVIS.md`).

| Chemin | Contenu |
| --- | --- |
| `commun/` | la carte, la même pour les trois : `logique.js` (sans page, testée), `carte.{html,css,js}`, l'avis et les licences partagées |
| `<appli>/appli.json` | ce qui change : noms, formats, mémoire annoncée, commits des sources |
| `<appli>/paquet/` | le gabarit du paquet : `plugin.json` et le modèle de carte |
| `<appli>/licences/` | licence MIT, `NOTICE` et `ATTRIBUTION.md` de l'appli, à redistribuer avec elle |
| `compiler.sh`, `emballer.sh` | des sources au build, du build au `.binome-plugin` |

Les builds et les paquets (16 à 41 Mo) ne vont pas dans le dépôt.

```sh
./compiler.sh gridcraft /tmp/sources /tmp/build/gridcraft     # un quart d'heure
./emballer.sh gridcraft /tmp/build/gridcraft /tmp/gridcraft.binome-plugin
```

`emballer.sh` retire les sections de débogage du WebAssembly et rend, à build
égal, un fichier identique à l'octet près. `cataloguer.mjs <adresse> <paquet>…`
écrit ce que `plugins/catalogue.json` dit de ces paquets, une fois publiés à cette adresse. Pour une nouvelle version : changer
`version` dans `plugin.json`, les commits et `wasmBindgen` dans `appli.json`
(d'après le `craft-i18n.rev` et le `Cargo.lock` de l'appli), et recopier ses licences.

## La carte

- Rien ne se charge avant le clic sur « Ouvrir ». « Fermer le logiciel »
  recharge la page de la carte : la mémoire est rendue.
- Elle ne lit et n'écrit que le fichier de son réglage. L'accord que Binome
  demande à chaque écriture d'une carte (réglage « card ») vaut ici aussi.
- Un fichier changé sur le disque : « Recharger » ou « Garder ma version ».
  Enregistrer par-dessus un changement l'emporte, et la carte le dit.
- « Enregistrer sous » et les exports ne sont pas encore possibles : elle le dit.
- Un travail pas enregistré (`binome.travail`) : Binome ne recharge plus la carte
  seul, et demande avant de quitter le canevas, le projet ou la page.

## Tests

```sh
node --test plugins/artcraft/tests/*.test.mjs          # la logique, l'emballage
node plugins/artcraft/tests/essai-reel.mjs <appli> <paquet> <fichier> <captures>   # dans le vrai Binome
```
