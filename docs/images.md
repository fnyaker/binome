# Carte Image : créer et retoucher des images

Une image du projet, à créer d'après une description ou à retoucher. Deux façons
de retoucher, au choix à chaque fois :

- **Outils** : des calculs exacts (recadrer, lumière, couleurs, fond transparent…) et
  des scripts. Rien n'est inventé : pas d'artefact d'IA, le même geste donne la même image.
- **Modèle** : un modèle d'images redessine d'après une consigne. Il peut tout
  faire, mais il invente. Avec une zone, tout ce qui est en dehors reste intact.

Modèle de carte `image`, manifeste `{ "image": true }`, paramètre `chemin` (sorte
`fichier`) : l'interface la dessine elle-même, comme la carte Fichier.

## 1. La carte

Sans image : « Créer » (une description, un format), ou « Choisir une image » du projet.
Avec une image, trois panneaux :

| Panneau | Ce qu'on y fait |
| --- | --- |
| Outils | des opérations qui s'empilent, avec un aperçu immédiat ; chacune se règle, se masque, se déplace ou se retire |
| Modèle | une consigne, une zone facultative, un modèle à choisir ; dit ce qui part, et où |
| Script | ImageMagick ou Python, dans un conteneur sans réseau |

- Rien ne change sur le disque avant un geste. « Enregistrer une copie » écrit à côté
  (`photo-2.png`) ; « Remplacer » écrit le fichier lui-même, s'il n'a pas changé
  entre-temps. L'ancienne version reste dans celles du projet, sauf au-delà de 5 Mio
  ([code.md](code.md) § 2) : la carte le dit avant de remplacer.
- Depuis la carte, un modèle ou un script écrit toujours un nouveau fichier. La carte passe dessus,
  garde le chemin d'avant (« Comparer », « Revenir à l'image d'avant ») et le
  travail continue page fermée.
- « Ouvrir dans la carte Fichier » pour annoter ; un logiciel d'images installé en
  plugin (PhotoCraft…) ouvre le même fichier : quand il enregistre, la carte se recharge.

État de la carte : `operations` (la pile en cours, un tableau du § 2, chaque
opération pouvant porter `masquee: true`) et `avant` (le chemin d'avant). La pile est
donc partagée, annulable, et lue par un agent avec `lire_carte`.

## 2. Les opérations

Appliquées dans l'ordre, sur l'image à sa vraie taille, 50 au plus. Une zone est
`[x, y, largeur, hauteur]`, de 0 à 1, sur l'image telle qu'elle est à cette étape,
x vers la droite, y vers le bas. Sans zone : toute l'image. Un réglage va de −100 à
100 et vaut 0 s'il est absent.

| `op` | Champs |
| --- | --- |
| `recadrer` | `zone` (demandée) |
| `tourner` | `degres`, de −180 à 180, sens des aiguilles d'une montre ; un quart de tour est exact, un autre angle recadre pour ne pas laisser de coin vide |
| `retourner` | `sens` : `horizontal` ou `vertical` |
| `redimensionner` | `largeur`, `hauteur` en pixels, de 1 à 10 000 ; une seule garde les proportions |
| `lumiere` | `exposition`, `contraste`, `ombres`, `hautesLumieres`, `zone?` |
| `couleurs` | `saturation` (−100 : noir et blanc), `temperature`, `zone?` |
| `nettete` | `force`, de 0 à 100, `zone?` |
| `flou` | `force`, de 0 à 100 (en millièmes du plus grand côté), `zone?` |
| `cacher` | `zone` (demandée), `couleur?` (`#000000`) : un rectangle plein, rien ne se retrouve dessous |
| `fondTransparent` | `couleur?` (absente : celle des bords), `tolerance?` (0 à 100, 15) : efface le fond uni qui touche les bords |
| `fondUni` | `couleur` : ce qui est transparent prend cette couleur |

Lus : PNG, JPEG, WebP, GIF (sa première image), BMP, TIFF ; 50 Mio et 50 millions de
pixels au plus. L'orientation EXIF est appliquée, le profil de couleur gardé, les autres
métadonnées (lieu, appareil) retirées. Tout se calcule en 8 bits par couleur.
Écrits : PNG, JPEG, WebP (sans perte), d'après l'extension ; un JPEG n'a pas de
transparence, elle devient blanche.

Code : crate `binome-images`, sans réseau ni fichier : des octets, une pile, des octets.

## 3. Les scripts

`sh` ou `python`, 20 000 caractères au plus. L'image est dans `$ENTREE`, le résultat
s'écrit dans `$SORTIE` (un PNG, sauf si le nom voulu a une autre extension). L'image de conteneur
`binome-images:<empreinte>` a ImageMagick, Python, Pillow, NumPy et
scikit-image ; elle se construit au premier script (quelques minutes).

Un script attend sa place sur la machine, comme une recette ([machines.md](machines.md)).

Le conteneur n'a ni réseau, ni privilège, ni secret, ni dossier du projet : la seule
image, en lecture. Cinq minutes au plus, 50 Mio en sortie, vérifiée comme une image
avant d'être écrite. Sans moteur de conteneurs, un script est refusé, jamais lancé sur
le PC ; les opérations du § 2 marchent toujours.

## 4. Les modèles

Réglages, rubrique « Images et captures » : une liste de modèles, au départ vide (rien ne part
nulle part sans que l'humain l'ait réglé).

```ts
interface ModeleImage { id: string; nom: string; sorte: "openai" | "gemini"; adresse: string; modele: string }
```

- `openai` : l'API d'images d'OpenAI (`/images/generations`, `/images/edits`), que
  parlent aussi des serveurs locaux (stable-diffusion.cpp, LocalAI…). `gemini` : l'API de Google.
- `adresse` est la base (`https://api.openai.com/v1`, `http://127.0.0.1:1234/v1`,
  `https://generativelanguage.googleapis.com/v1beta`). `http` n'est accepté que vers ce PC ou le
  réseau local. Une redirection n'est pas suivie.
- La clé est dans le trousseau, sous `images/<id>` : jamais rendue, jamais donnée
  à un agent, masquée dans les erreurs.
- « Essayer » demande au serveur la liste de ses modèles, sans rien créer ni payer.

**La zone.** Binome envoie un carré autour de la zone, pas toute l'image, quand
elle tient dedans. Au retour, seuls les pixels de la zone changent, avec un bord fondu ;
les autres sont ceux d'avant, à l'octet près. Sans zone, le modèle rend toute l'image, à
sa taille à lui.

**Agents.** Un modèle qui n'est pas sur ce PC coûte et fait sortir une image : l'appel
d'un agent demande l'accord de l'humain, catégorie `image` (« Image demandée à un
service »), avec la consigne, l'image et le service. Un modèle local n'en demande pas.

## 5. API

Sous `/api/projects/{id}/images`, jeton exigé. Une erreur est un texte clair.

| Route | Effet |
| --- | --- |
| `POST apercu { chemin, operations, cote? }` | l'image retouchée en PNG, `cote` pixels au plus de côté (1 600) ; en-têtes `x-image-largeur` et `x-image-hauteur` : sa vraie taille |
| `POST enregistrer { chemin, operations, vers, base?, qualite?, nom }` | `{ chemin, empreinte, largeur, hauteur }` ; `vers` vide : un nom libre à côté ; `vers` existant : `base` doit être son empreinte (409) ; `qualite` : JPEG, de 1 à 100 (90) |
| `POST creer { modele, description, format, transparent?, vers?, carte? }` | `Travail` ; `format` : `carre`, `paysage`, `portrait` ; `vers` vide : `images/<premiers mots>.png` |
| `POST modifier { modele, chemin, description, zone?, vers?, carte? }` | `Travail` |
| `POST script { chemin, langage, script, vers?, carte? }` | `Travail` |
| `GET travaux` | `{ travaux: Travail[] }`, le plus récent d'abord, 20 au plus |
| `DELETE travaux/{travail}` | arrête un travail en cours, dont plus rien ne s'écrit, et l'oublie |

```ts
interface Travail { id: string; carte: string | null; quoi: "creer" | "modifier" | "script";
  texte: string; /** Ce qui se passe : « Le modèle dessine… » */ etape: string; depuis: string;
  etat: "encours" | "fini" | "erreur"; /** Le fichier écrit. */ chemin: string | null; raison: string | null }
```

WebSocket : `{ type: "imageTravail", travail }` à chaque étape. Fini avec une `carte`, le
moteur règle lui-même son `chemin`, son `avant`, et vide sa pile.

Modèles (application) : la liste est `imageModels` dans les réglages (`PUT /api/settings`).

| Route | Effet |
| --- | --- |
| `GET /api/images/modeles` | `{ modeles: { id, nom, modele, local, cle }[] }` ; `cle` : une clé est gardée |
| `PUT /api/images/modeles/{id}/cle { valeur }`, `DELETE` | garde, retire |
| `POST /api/images/essai { modele: ModeleImage, cle? }` | `{ modeles: string[] }` ; `cle` absente : celle gardée |

Depuis un appareil associé, les deux dernières lignes demandent « Peut changer les réglages ».

## 6. Outils des agents

- `creer_image { description, chemin?, modele?, format?, transparent?, carte? }`.
- `retoucher_image { chemin, operations | script + langage, vers?, carte? }` : les outils du
  § 2 ou un script. À préférer dès qu'il suffit.
- `retoucher_par_modele { chemin, description, zone?, modele?, vers?, carte? }`.
- `suivre_image { travail }` : attend un travail long.

Chacun rend le chemin, la taille et l'image réduite. Au bout de deux minutes environ, il rend l'id du
travail, qui continue. Un agent écrit un nouveau fichier, sauf `vers` égal à `chemin`. Il ne lit et
n'écrit que ce que ses dossiers permettent ; dans sa copie, il travaille sur sa copie.

## 7. Pas dans cette livraison

Écrire du texte dans l'image par une opération (un script le fait), les calques (PhotoCraft),
le RAW, le HEIC et l'AVIF, plusieurs propositions d'un coup.

## Tests

Unitaires (`binome-images`) : chaque opération au pixel, orientation, profil, bornes, zone recollée.
Intégration (`tests/chat/images_retouche.rs`) : routes, faux serveurs OpenAI et Gemini, faux conteneur, droits,
accords, arrêt. Navigateur (`e2e/image.spec.ts`) : créer, empiler, enregistrer, modifier une zone, les deux thèmes, téléphone.
