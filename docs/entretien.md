# Entretien : place, mises à jour, journal technique, hors ligne (chantier 19)

Réglages, rubrique « Entretien ». Rien ne s'y efface et rien ne
s'y installe sans un geste de l'humain, sauf la mise à jour des plugins que
Binome propose (§ 2).

## 1. La place sur le disque

| Poste | Lignes | Ce qui reste toujours |
| --- | --- | --- |
| Images de conteneurs | une par image que Binome a construite, reconnue à son nom exact (`binome-<sorte>:<empreinte>`) | celle dont un conteneur, même arrêté, est fait |
| Modèles | ceux que Binome a téléchargés (voix, recherche par le sens), entiers ou non | celui qui se télécharge, et ceux que les réglages de l'application ou d'un projet emploient |
| Compilations et téléchargements | par projet : cache de Cargo, dossier personnel des recettes | les modules des cartes ; tout, si le projet travaille |
| Corbeille | un projet supprimé par ligne | |
| Sauvegardes | par projet : les automatiques, sauf la dernière | la dernière automatique, celles faites à la main ou avant une conversion ou une restauration |
| Documents des cartes | par projet : ceux que plus rien ne cite, déposés depuis plus d'une heure ([back-end.md](back-end.md) § 5) | ceux qu'une carte, un document, un flux ou un message cite |
| Versions des fichiers | par projet | la dernière mesure des fichiers ; tout, si le projet travaille |

« Nettoyer » dit d'abord ce qui sera perdu et ce que cela rend. La ligne est
relue juste avant d'effacer : si elle a disparu ou si elle sert entre-temps, le
moteur refuse et dit pourquoi. Un projet « travaille » quand un agent, une
recette, des tests ou un flux y est en marche, ou qu'un message y attend.

- Un fichier à plusieurs liens (les sauvegardes) n'est compté qu'une fois, et
  « rend » ne compte que ce que le disque retrouve vraiment.
- Vider un projet de la corbeille retire aussi ses secrets du trousseau ; si le
  trousseau ne répond pas, le projet reste.
- Une image n'est jamais retirée de force : le moteur de conteneurs a le
  dernier mot.
- Un appareil distant sans le droit « réglages » n'y a pas accès, pas même pour
  lire : les lignes nomment tous les projets.

**API** : `GET /api/place`, `POST /api/place/nettoyer` `{ cle }` (409 : la ligne
sert, ou n'est plus là).

**Limites** : les images partagent des couches, en retirer une rend parfois
moins que sa taille. Les couches sans nom d'une vieille construction ne sont pas
listées, faute de savoir si elles sont à Binome : `podman image prune` les
retire. Les modèles d'un autre logiciel (VoxType, Ollama…) ne se nettoient pas
d'ici.

## 2. Les mises à jour

Binome regarde s'il existe plus récent, prévient, et s'arrête là. Seuls les
plugins de son catalogue se mettent à jour seuls.

- **Binome** : la dernière version publiée sur `github.com/fnyaker/binome` ;
  tant qu'aucune ne l'est, la branche `main`, comparée au commit dont vient le
  programme (`crates/binome/build.rs`). Une branche à soi se compare par date.
- **Harness** : la version de chaque paquet npm est épinglée
  (`crates/binome-agents/src/versions.rs`), dans l'image comme pour les
  adaptateurs lancés par `npx`. « Passer à la dernière » prend celle que la
  vérification a vue ; la prochaine session reconstruit l'image. « Version
  d'origine » revient à celle livrée avec Binome. L'ancienne image se retire
  dans la place sur le disque.
- **Plugins** : le catalogue de la release `plugins` de Binome. Un plugin installé
  de là passe à sa nouvelle version, sauf si elle demande plus de droits : elle
  attend alors un accord ([plugins.md](plugins.md) § 7).

Antigravity vient d'une archive, pas de npm : sa version et ses sommes changent avec
Binome (`Archive`, `catalog.rs`, d'après le registre ACP), l'écran le dit « Non
vérifié ».

Réglage « Chercher des mises à jour » : une fois par jour (par défaut, la
première deux minutes après le lancement) ou à la demande. Les demandes sont les
mêmes chez tout le monde : le dépôt de Binome, le catalogue des plugins et **tous**
les paquets npm des harness, sous le nom « binome », sans version, commit ni harness employé. GitHub
et npm voient l'adresse IP, comme tout site.

La cloche le dit une fois pour ce qui tourne ; d'autres versions publiées ensuite
ne la rallument pas.

Mettre Binome à jour (l'écran donne ces lignes avec le bon dossier, à copier) :

```sh
# Binome arrêté (Ctrl+C dans son terminal)
cd <le dossier du dépôt>
git pull
cd web && npm install && npm run build && cd ..
cargo run --release -p binome
```

**API** : `GET /api/mises-a-jour`, `POST /api/mises-a-jour/verifier`,
`PUT /api/mises-a-jour/harness/{id}` `{ versions: { paquet: version } }` : la
version d'origine, celle en place ou la dernière vue, rien d'autre.
`BINOME_MAJ_NPM`, `BINOME_MAJ_GITHUB` et `BINOME_MAJ_PLUGINS` remplacent les adresses.

**Limites** : un dépôt privé ne se lit pas sans compte, l'état est alors
« Inconnu ». Le harness installé sur le PC (sans conteneur) garde sa propre mise
à jour ; sa version est seulement comparée. L'image de base (Debian, Node 22) et
les outils qu'elle ajoute ne sont pas suivis : ils se renouvellent quand l'image
se reconstruit. Une version neuve n'est pas essayée par Binome : si le harness ne
répond plus, « Version d'origine ».

## 3. Le journal technique

Réglages, « Diagnostic » : ce que le moteur écrit dans son terminal, gardé sur le
PC dans `<projets>/.journal/` (deux fichiers, lisibles par leur propriétaire
seul), jamais envoyé.

- **Borné** : 5 Mo par défaut, 100 au plus, 0 l'éteint et l'efface. Le plus
  vieux part quand la place manque ; une ligne énorme est coupée.
- **Masqué à l'écriture** : le dossier personnel devient `~`, le jeton de Binome
  et les secrets déjà lus deviennent `[secret NOM]`. **Masqué encore à la
  lecture**, avec tous les secrets du coffre, ceux de chaque projet compris. Si le
  trousseau ne répond pas, le journal reste fermé.
- L'écran montre les 500 dernières lignes, filtrées à la demande ; « Exporter »
  donne tout dans un fichier texte. Un appareil distant sans le droit « réglages »
  n'y a pas accès.

**API** : `GET`, `DELETE /api/journal-technique`, `GET …/export`. `RUST_LOG`
règle les détails, comme pour le terminal.

**Limites** : un secret écrit autrement que tel quel (encodé, coupé sur deux
lignes) n'est pas reconnu ; un secret effacé du coffre ne se masque plus dans ce
qui était déjà écrit. Les noms des projets et des agents y sont.

## 4. Sans Internet

Quand le PC n'a plus Internet, « Sans Internet » apparaît près de la cloche
(l'icône seule au téléphone). Le toucher dit ce qui marche encore sur ce PC
(canevas, code, sauvegardes, modèles locaux qui répondent, dictée, voix et
recherche par le sens installées) et ce qui attend. L'état part tout seul.

Le moteur le déduit **sans rien envoyer** : aucune route vers l'extérieur
(`/proc/net/route`, `ipv6_route`), ou aucune réponse, ni de GitHub ni de npm, à
la dernière vérification des mises à jour (oublié après 65 minutes). Dans le
doute, il se tait. À ne pas confondre avec « Hors ligne », dans le panneau : là,
c'est l'interface qui ne joint plus le moteur.

L'interface ne charge rien d'ailleurs : polices, icônes et bibliothèques sont dans
le programme. Un test lit toutes les sources, un autre ouvre les écrans et les
cartes livrées avec tout hôte étranger coupé.

**API** : `GET /api/connexion` → `{ internet, marche, attend }`.

**Limites** : une box allumée mais coupée du monde ne se voit qu'à la
vérification suivante ; sous macOS, seulement par elle. Un paquet npm épinglé
déjà pris par `npx` ressert sans Internet, le premier lancement en a besoin.

## Tests

`cargo test -p binome-store poids`, `-p binome-agents images`, `-p binome-agents versions`, `-p binome-server
entretien`, `-p binome --test journal`, `web/src/entretien.test.ts`, `web/src/journalTechnique.test.ts`, `web/src/internet.test.ts`, `web/e2e/entretien.spec.ts`,
`web/e2e/hors-ligne.spec.ts`.
