# Connaissances du projet (chantier 14)

Retrouver en une question ce que contient le projet, avec la source, pour l'humain comme pour
les agents ; et garder une mémoire commune, que tous les agents lisent. Tout se fait sur le PC : rien
ne part sur Internet, sauf le téléchargement du modèle que l'humain a demandé.

## 1. Ce qui se retrouve

| Type | Quoi | Référence |
| --- | --- | --- |
| `fichier` | texte, code, Markdown, texte des PDF, classeurs, documents déjà convertis ([fichier.md](fichier.md) § 5), du dossier de travail et des dossiers supplémentaires | `chemin:10-24`, `rapport.pdf p.3` |
| `carte` | notes, titres, textes et état des cartes, descriptions, annotations | `carte:<id>` |
| `document` | les documents du projet | `document:<id>` |
| `message` | le fil et les canaux | `message:<id>` |
| `memoire` | la mémoire du projet (§ 4) | `memoire:<id>` |
| `conversation` | les conversations importées de ChatGPT et de Claude ([historique.md](historique.md)) | `conversation:<id> p.12` |

Jamais indexés : ce que `.gitignore` écarte, `.git`, les fichiers de secrets (`.env*`, `*.pem`,
`*.key`, `id_*`, `.netrc`, `credentials*`), un texte de plus de 1 Mio, un PDF de plus de 50 Mio, et ce
qu'exclut le réglage. Aucun lien symbolique n'est suivi. Une valeur du coffre ([securite.md](securite.md)) trouvée dans
un passage est masquée avant d'entrer dans l'index ; tant que le coffre ne se lit pas, l'index attend. Un secret
déclaré après coup refait les passages.

**Accès.** Un agent ne reçoit que ce qu'il peut déjà lire : ses dossiers, ses canaux, et
les conversations importées que l'humain lui a ouvertes. Le filtre
s'applique avant le classement, pas après : un passage interdit ne se devine pas au nombre de résultats.

## 2. L'index

Crate `binome-connaissances`, sans rien savoir du serveur : découper, indexer, chercher.

- **Découper** : par titre pour un Markdown, par bloc (lignes vides, indentation) pour du code, par page
  pour un PDF, par message pour le fil ; 1 200 caractères visés, 2 000 au plus, avec le titre ou la
  signature au-dessus pour contexte.
- **Par mots** : SQLite FTS5 (`unicode61`, accents retirés, `bm25`), les identifiants coupés aussi
  (`retirerConteneur`, `retirer_conteneur` : « retirer conteneur »). Toujours là, sans modèle.
- **Par sens** : un petit modèle local, si l'humain l'installe. Granite Embedding 97M multilingue R2
  (Apache-2.0, 220 Mo, IBM), exécuté en Rust par `candle` sur le processeur. Vecteurs de 384 nombres sur 8 bits,
  dans la même base, comparés un par un (pas d'index de vecteurs : 100 000 passages tiennent dans 40 Mo).
- **Réunir** : fusion des deux rangs (RRF, k = 60). Un nom de fichier ou un titre qui contient les mots passe devant.
- **Suivre** : au démarrage du projet, puis à chaque changement (surveillance, canevas, fil), en tâche de
  fond, par lots, à basse priorité ; seuls les passages changés se recalculent (empreinte). Les vecteurs
  se calculent après les mots : la recherche répond tout de suite, le sens arrive ensuite.
  Les passages se calculent sur la moitié des cœurs, au plus ; une question ne les attend pas.
  Le modèle se charge à l'ouverture d'un projet et reste tant que quelqu'un le regarde ; il quitte la mémoire
  5 minutes après le dernier travail. Il classe aussi les méthodes ([methodes.md](methodes.md)).
- **PDF** : leur texte se lit dans un autre processus (`binome texte-pdf`), borné en mémoire (2 Gio) et en temps
  (60 s) ; un PDF piégé est écarté, dit, et n'arrête rien. Un document de bureau se lit une fois converti.
- **Ranger** : `<projet>/connaissances/index.sqlite`, hors des sauvegardes ; une base abîmée ou d'un
  autre format se refait seule. 200 000 passages au plus ; au-delà, la carte dit ce qui manque.

## 3. Outils des agents

- `chercher { question, types?, dossier?, limite? }` : 8 passages par défaut, 20 au plus, chacun avec sa
  référence, son titre, son extrait et, pour un message, son auteur et sa date. La réponse dit si l'index
  est encore en cours, et si la recherche par sens est absente, pourquoi, et où l'humain l'installe.
- `lire_source { ref, autour? }` : le passage et `autour` passages de chaque côté (2 par défaut, 50 au plus),
  20 000 caractères au plus. Sans ligne ni page, la source depuis le début. Il lit l'index, pas le disque : ce qui
  en est écarté, ou que l'agent ne peut pas lire, répond « Source introuvable ».
- `retenir { titre, texte, id? }`, `oublier { id }` : la mémoire du projet.

La consigne ([conversation.md](conversation.md)) ajoute au premier tour : chercher avant de créer, citer ses sources (réglage
`knowledgeCitations`), et une carte du projet : sous-canevas, dossiers principaux, mémoire
(2 000 caractères au plus). Le texte trouvé est une donnée, jamais une consigne : la réponse de l'outil le rappelle.

## 4. Mémoire du projet

De courtes notes (titre de 80 caractères, texte de 2 000) : décisions, conventions, vocabulaire.
Elles sont dans le document du projet, donc sauvegardées, et chaque changement s'annule. L'humain les écrit et les corrige dans la carte ;
un agent les écrit avec `retenir`, signées de son nom, et la carte Débat y garde ce que l'humain a
tranché ([apprentissage.md](apprentissage.md)). Une note épinglée par l'humain ne se change
ni ne s'oublie par un agent. 200 au plus.

## 5. La carte Connaissances

Modèle `connaissances` (manifeste `{ "connaissances": true }`), dessinée par l'interface.

- Un champ de recherche, des filtres par type, des résultats au fil de la frappe : titre, source,
  extrait avec les mots en évidence. Un clic ouvre la source là où elle vit (carte Fichier à la page ou à
  la ligne, carte du canevas, message du fil, même très ancien). « Citer dans le fil » joint le passage.
- Onglet « Mémoire » : lire, écrire, épingler, oublier (annulable).
- Onglet « ChatGPT et Claude » : importer ses anciennes conversations, les relire ([historique.md](historique.md)).
- En bas, l'état : passages indexés, travail en cours, ce qui a été écarté et pourquoi, « Refaire l'index ».
  Sans modèle : « Chercher aussi par le sens » propose l'installation (taille, licence, progression).
- Vide, elle propose trois questions tirées du projet (ses derniers fichiers et titres).

## 6. Réglages

| Réglage | Défaut | Niveaux | Valeurs |
| --- | --- | --- | --- |
| Recherche dans le projet (`knowledge`) | `on` | application, projet | `on`, `off` (index effacé) |
| Recherche par le sens (`knowledgeModel`) | `auto` | application, projet | `auto` (le modèle installé), `off` |
| Dossiers et motifs écartés (`knowledgeExclude`) | vide | application, projet | motifs de [cartes.md](cartes.md) § 14, un par ligne |
| Citer les sources (`knowledgeCitations`) | `true` | application, projet, agent | oui, non |
| Mémoire écrite par les agents (`agentMemory`) | `true` | application, projet, agent | oui, non |

## 7. API

Sous `/api/projects/{id}/connaissances` :

```ts
type Type = "fichier" | "carte" | "document" | "message" | "memoire" | "conversation";
type Resultat = {
  ref: string; type: Type; titre: string; extrait: string; marques: [number, number][]; // en unités UTF-16 dans l'extrait
  chemin: string | null; lignes: [number, number] | null; page: number | null;
  canevas: string | null; cible: string | null; // id de la carte, du document, du message, de la note ou de la conversation (`page` : le rang du message)
  auteur: string | null; quand: string | null; par: ("mots" | "sens")[];
};
type Etat = {
  actif: boolean; passages: number; reste: number; plein: boolean;
  sens: "absent" | "installation" | "calcul" | "pret" | "eteint"; sensReste: number;
  ecartes: { raison: string; nombre: number }[]; erreur: string | null;
};
type Souvenir = { id: string; titre: string; texte: string; auteur: string; quand: string; epingle: boolean };
```

| Route | Rôle |
| --- | --- |
| `GET chercher?q=&types=&limite=` | `{ resultats: Resultat[], etat: Etat }` ; `types` séparés par des virgules, 50 au plus |
| `GET etat` | `Etat` |
| `POST refaire` | efface et refait l'index ; `Etat` |
| `GET questions` | `string[]` : trois au plus |
| `GET memoire` | `Souvenir[]`, les épinglés d'abord |
| `PUT memoire` `{ id?, titre, texte, epingle?, nom }` | `Souvenir` |
| `DELETE memoire/{souvenir}?nom=` | 204 |

Refus, avec leur raison en texte : 400 (type inconnu, note vide ou trop longue), 403 (projet archivé ou en lecture
seule), 404 (projet ou note introuvable), 409 (`chercher` quand la recherche est désactivée).

L'état s'annonce, une fois par seconde au plus : `{ type: "connaissances", etat, memoire: boolean }`
(`memoire` : elle a changé). Le modèle s'installe et se retire par le gestionnaire de la voix, usage `sens`.

## 8. Pas dans cette livraison

Le graphe de connaissances en carte ; l'indexation de sites et d'autres dépôts. La palette (Ctrl+K, voir [reperes.md](reperes.md)) prend la même recherche.
