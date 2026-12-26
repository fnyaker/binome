# Montrer son écran

L'humain joint des images à ses messages : une image collée, déposée ou choisie,
un moment de son écran partagé, ou une capture prise hors du navigateur. Un agent
qui lit les images les reçoit ; pour un autre, Binome le dit avant l'envoi.

**Rien n'est capturé sans un geste, et une image ne part qu'avec le message.**

## 1. Joindre une image

| Geste | Où |
| --- | --- |
| Coller (`Ctrl+V`) | dans le champ de la conversation |
| Déposer un fichier | sur le panneau de la conversation (sur le canevas, il devient une carte, voir [cartes.md](cartes.md) § 14) |
| « Image » | choisir un ou plusieurs fichiers |
| « Photo » | sur un écran tactile : l'appareil photo |
| « Partager l'écran » | § 2 |
| `binome capture` | § 4 |

PNG, JPEG, GIF et WebP. Tout autre fichier (un SVG, un PDF…) est copié dans
`deposes/` du dossier de travail et son chemin s'écrit dans le message : l'agent
peut l'ouvrir. Un dossier ne se dépose pas : Binome dit de le partager (voir
[dossiers.md](dossiers.md)). L'image jointe montre une vignette au-dessus du champ, avec « Retoucher » et
« × ». Un message peut n'avoir que des images.

**Avant l'envoi, la page redessine l'image.** Restent les pixels : la position GPS,
l'auteur et le reste des informations cachées disparaissent, et un GIF animé
devient sa première image. Une photo reste en JPEG, le reste passe en PNG. Trop
lourde, l'image est réduite jusqu'à tenir dans la limite ; 4096 pixels au plus.

## 2. Partager son écran

« Partager l'écran » ouvre le choix du navigateur : un écran, une fenêtre ou un
onglet. Rien n'est encore capturé. Tant que le partage est ouvert, le témoin
« Écran partagé » reste visible, même conversation repliée :

- **Capturer**, ou `Ctrl+Alt+C` (réglable) : l'image de ce moment se joint au
  message. Sans partage ouvert, le raccourci ouvre le choix.
- **Clip** : la page regarde le partage pendant 5 secondes (réglable) et garde au
  plus 4 images (réglable), celles où l'écran change. Aucune vidéo n'est
  enregistrée ni envoyée.
- **Arrêter** : ferme le partage. Quitter le projet aussi.

Le raccourci ne marche que si Binome a le clavier ; ailleurs, voir § 4. Un clip
peut commencer dans Binome et continuer pendant qu'on passe à la fenêtre
partagée ; le navigateur ralentit alors les regards à un par seconde environ.

**Images clés** (`imagesCles`, `web/src/captures.ts`, fonction pure) : quatre fois
par seconde, l'image est réduite à 64 × 36 cases grises. L'écran a changé quand au
moins une case sur 200 diffère de plus de 16 niveaux de la dernière image gardée.
S'il y en a trop, restent la première, la dernière et les plus grands changements.

## 3. Retoucher

« Retoucher » ouvre l'image : **Recadrer**, **Flouter**, **Dessiner**, et « Annuler
le geste ». Tout se passe dans la page : seule l'image retouchée part, l'original
ne la quitte pas.

**Le flou est sans retour.** Un flou doux garde assez d'information pour deviner un
texte. Ici, la zone devient quelques gros pavés unis (la moitié de son petit côté,
au moins 32 pixels), aux couleurs arrondies ; les pixels d'origine sont effacés.

Binome masque les secrets de son coffre dans les textes, pas dans une image : un
mot de passe visible à l'écran se floute à la main.

## 4. `binome capture`

```sh
binome capture                      # choisir une zone
binome capture --ecran              # tout l'écran
binome capture --fichier image.png  # une image déjà prise
binome capture --projet "Ma maison" # un autre projet ouvert
binome capture --outil spectacle    # un autre outil que le premier trouvé
```

À lier à un raccourci du bureau (sous Hyprland :
`bind = SUPER SHIFT, S, exec, binome capture`). L'image attend dans le message en
cours du projet ouvert, celui où l'humain a bougé en dernier. **Elle n'est jamais
envoyée toute seule.** Lancée sans terminal, la commande dit le résultat par une
notification (`notify-send`, s'il est là). Avec un autre dossier de projets, lui
donner le même `--data` qu'au moteur.

Les outils sont une donnée, `crates/binome-agents/src/outils-capture.json` : screencapture
(macOS), grim et slurp, Spectacle, gnome-screenshot, xfce4-screenshooter, maim,
scrot. Le premier installé qui sert la session (Wayland ou X11) est pris. En
ajouter un : son `id`, les `commands` nécessaires, et ses commandes `zone` et
`ecran`, où `{fichier}` est l'image à écrire. Si aucun n'est installé, la commande
nomme ceux qui servent cette session et rappelle `--fichier`. Si le moteur ne
prend pas l'image (arrêté, aucun projet ouvert), elle garde l'image et dit où.

**Comment elle trouve le moteur.** En démarrant, le moteur écrit `.moteur.json`
(son port et un jeton) dans le dossier des projets, lisible par l'humain seul
(droits 0600), et le retire en s'arrêtant. Ce jeton n'est pas celui de l'interface :
il ne sert qu'à déposer une capture. Un agent réglé « Sur le PC, sans conteneur »,
qui peut lire ce fichier, n'y gagne donc rien d'autre. La commande envoie l'image à
`127.0.0.1`, jamais par un proxy.

Une capture en attente reste **en mémoire** : ni sur le disque, ni chez un agent.
Elle disparaît quand elle est envoyée ou écartée, ou quand le moteur s'arrête.

## 5. Agents qui lisent les images, ou pas

ACP l'annonce (`promptCapabilities.image`). Binome le sait par la session de
l'agent ; sans session, par ce que son harness a annoncé à la détection.

| Destinataire | Avant l'envoi | À l'envoi |
| --- | --- | --- |
| les lit | rien | un bloc ACP `image` par image (base64 et type), après le texte |
| ne les lit pas | « Assistant ne lit pas les images… » : « Envoyer à Œil » (un agent du projet qui les lit) ou « Envoyer quand même » | l'agent a le texte et le nom des images ; le fil le dit |
| on ne sait pas encore | une note le dit | l'un ou l'autre ; le fil dit si l'image n'a pas été transmise |

Dans un canal privé, tous les membres reçoivent : seul « Envoyer quand même » est
proposé. Une commande de Binome (`/vider`…) n'emporte pas d'image : elles restent
jointes pour le message suivant. Un harness peut lire les images quand le modèle
choisi, lui, ne les comprend pas : ACP ne le dit pas, donc Binome non plus.

Une image illisible au moment de l'envoi (effacée du disque) est annoncée dans le
fil. Aucune n'est perdue en silence.

## 6. Dans le fil et sur le disque

Le message garde une **référence** (`id`, `name`, `mime`, `size`), pas les octets.
L'image est dans `<projet>/images/<id>.<ext>`, donc sauvegardée et supprimée avec
le projet. Une image envoyée au moteur mais citée par aucun message est effacée à
une ouverture du projet, après 24 heures.

Dans le fil, une vignette ; un clic l'agrandit, et « Poser dans le canevas » en
fait une carte, avec une copie dans le dossier de travail.

Un agent qui lit un canal (`lire_canal`) voit le nom des images, pas leur contenu.

## 7. Réglages

Réglages, « Images et captures » :

| Réglage | Défaut | Bornes | Projet |
| --- | --- | --- | --- |
| Taille d'une image (`imageMaxMb`) | 5 Mo | 1 à 20 | oui |
| Images par message (`imageMaxCount`) | 8 | 1 à 20 | oui |
| Clip : durée (`clipSeconds`) | 5 s | 1 à 30 | oui |
| Clip : images gardées (`clipFrames`) | 4 | 2 à 20 | oui |
| Raccourci (`captureShortcut`) | `Ctrl+Alt+C` | — | non |

Pas de niveau agent : c'est l'humain qui joint, et un message a plusieurs
destinataires.

## 8. Routes

Toutes demandent le jeton (`x-binome-token`), comme le reste de l'API.

| Route | Effet |
| --- | --- |
| `GET /api/projects/{id}/images` | les limites et le raccourci |
| `POST /api/projects/{id}/images?nom=` | range une image et rend sa référence |
| `GET /api/projects/{id}/images/{image}` | l'image (`nosniff`) |
| `POST /api/captures?nom=&projet=` | met une capture en attente dans un projet ouvert (409 sinon) |
| `GET`, `DELETE /api/projects/{id}/captures/{capture}` | la lire, la retirer |

Le moteur reconnaît le type **par le contenu**, pas par le nom (415 sinon), et
refuse une image trop lourde (413). Un message qui cite trop d'images, ou une image
inconnue, est refusé en entier ; le fil dit pourquoi. Messages WebSocket :
[conversation.md](conversation.md).

## 9. Tests

| Niveau | Ce qui est vérifié |
| --- | --- |
| Unitaires Rust | types par contenu, stockage, effacement des orphelines, bornes, choix de l'outil de capture |
| `cargo test -p binome-server --test chat images` | blocs reçus par un harness qui lit les images et par un autre, refus, jeton, captures en attente |
| `cargo test -p binome --test capture` | la vraie commande contre le vrai moteur, avec un faux outil |
| Unitaires front (`captures.test.ts`) | tri, flou, images clés, avertissements |
| Navigateur (`e2e/captures.spec.ts`) | coller, retoucher (les pixels floutés n'arrivent pas), partage simulé, clip, agent sans vision, capture du bureau |
