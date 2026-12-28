# Hublot : l'écran d'un bureau en conteneur

Hublot est la carte qui montre un petit bureau Linux, dans son conteneur. Ce
document en décrit les morceaux :

| Morceau | Où | Rôle |
| --- | --- | --- |
| `binome-hublot` | `crates/binome-hublot` | le calcul, sans écran ni réseau : messages, qualité, touches, gestes |
| `hublot-ecran` | `conteneurs/hublot` | le programme du conteneur : capture, vidéo, souris et clavier |
| la page | `web/src/hublot` | décoder, dessiner, envoyer les gestes |
| le moteur | `crates/binome-server/src/hublot` | partager la vidéo, garder la main, servir les agents |

## 1. Les pièces

labwc dessine les fenêtres sans écran ni carte graphique
(`WLR_BACKENDS=headless`, `WLR_RENDERER=pixman`). `hublot-ecran` lui demande ses
images et lui envoie les gestes par les protocoles Wayland de wlroots, et encode
avec x264. Rien n'est encodé quand personne ne regarde, ni quand l'image ne
change pas. Le pointeur est dessiné dans l'image : le message `2` est prévu, mais
labwc ne donne pas encore ce qu'il faut pour l'envoyer.

Le clavier du bureau est américain, quel que soit celui de la personne. La page
envoie la touche américaine du signe tapé, et en `texte` ce qui n'en a pas ; un
`texte` ignore les touches tenues, Maj et AltGr comprises.

Le programme **se connecte** à une socket Unix que le moteur a ouverte
(`HUBLOT_SOCKET`). Il n'en ouvre aucune : le conteneur ne peut pas mettre un
lien à la place. Il finit quand la socket se ferme, et rien ne se perd à l'arrêt
net : il ne garde aucun état.

## 2. Les messages

Sur la socket, chaque message est précédé de sa longueur (`u32`, 16 Mio au plus).
Dans un WebSocket, un message est une trame binaire. Les nombres sont en
gros-boutiste. Le premier octet dit la sorte.

Du bureau vers la page :

| Sorte | Suite |
| --- | --- |
| `1` image | `u8` codec (1 H.264 Annex B, 2 JPEG) · `u8` drapeaux (bit 0 : image clé) · `u32` numéro · `u16` largeur · `u16` hauteur de l'écran · `u16` haut de la bande · `u16` hauteur de la bande · les octets |
| `2` pointeur | `u16` x · `u16` y du point actif · un PNG (vide : pointeur caché) |
| `3` état | JSON `{ "largeur", "hauteur", "codec", "images", "debit" }` : à chaque changement ; `debit` en kbit/s, 0 sans plafond |
| `4` capture | `u32` id de la demande · un PNG |
| `5` réponse | JSON `{ "id", "erreur"? }` : la demande `id` est finie |

Vers le bureau, une seule sorte, `16`, suivie d'un objet JSON dont `t` dit quoi :

| `t` | Champs |
| --- | --- |
| `regarder` | `codecs` : ceux que la page sait lire, le préféré d'abord (`"h264"`, `"jpeg"`) ; `qualite` (§ 3) |
| `arreter` | plus personne ne regarde ; ce qui était tenu à la main est relâché. Le moteur l'envoie aussi quand la page disparaît |
| `cle` | une image clé, après une erreur de décodage ; en JPEG, toutes les bandes |
| `recu` | `numero` de la dernière image dessinée, `octets` reçus et `ms` écoulées depuis le `recu` d'avant ; toutes les 250 ms tant que des images arrivent. Le bureau écarte lui-même le temps où rien ne partait |
| `taille` | `largeur`, `hauteur` : 320 à 3840 par 240 à 2160, ramenés à un nombre pair |
| `souris` | `x`, `y` en points de l'écran |
| `bouton` | `bouton` (`"gauche"`, `"milieu"`, `"droit"`), `bas` |
| `molette` | `dx`, `dy` en crans (décimaux ; vers le bas et la droite : positif) |
| `touche` | `code` (`KeyboardEvent.code`), `bas` |
| `texte` | `texte` à taper, quelle que soit la disposition du clavier |
| `gestes` | `id`, `gestes` (§ 4) ; répond `5` |
| `capture` | `id`, `zone` ? `{ "x", "y", "largeur", "hauteur" }` ; répond `4`, ou `5` avec une `erreur` |

Un message inconnu ou mal fait est ignoré, jamais fatal ; s'il porte un `id`, la
réponse `5` dit l'erreur. `crates/binome-hublot/vecteurs.json` donne des messages
et leurs octets : les tests du Rust et de la page lisent le même fichier.

## 3. La qualité

`{ "mode": "auto" }`, ou `{ "mode": "manuelle", "images": 30, "debit": 4000,
"nettete": 25 }` : images par seconde (1 à 60), plafond en kbit/s (100 à 50 000,
0 : aucun), netteté (10 la meilleure, 45 la moins bonne).

En automatique, Hublot part de 30 images par seconde et 6 000 kbit/s, puis suit
les `recu` :

- **retard** : plus de 400 ms d'images envoyées et pas encore dessinées. Le débit
  passe à 70 % de ce qui est vraiment arrivé, au plus une fois par seconde ;
- **tout va bien** pendant 3 secondes alors que le débit sert à plus de la
  moitié : il monte de 15 % ;
- sous 1 500 kbit/s, 15 images par seconde ; sous 500, 8. Le débit reste entre
  150 et 20 000 kbit/s.

Dans les deux modes, avec plus de 2 secondes de retard, on n'envoie plus rien
jusqu'à ce que la page ait tout dessiné, puis on repart d'une image clé.

Quand l'image s'arrête, elle est renvoyée une fois, nette.

## 4. Les gestes d'un agent

Les noms sont ceux de l'outil « computer use » d'Anthropic, que les modèles
connaissent. Un geste : `{ "action", "coordinate"?, "text"?, … }`.

| `action` | Champs |
| --- | --- |
| `mouse_move` | `coordinate` `[x, y]` |
| `left_click`, `right_click`, `middle_click`, `double_click`, `triple_click` | `coordinate` ? ; `text` ? : touches tenues pendant le clic (`"ctrl"`, `"shift"`) |
| `left_mouse_down`, `left_mouse_up` | `coordinate` ? |
| `left_click_drag` | `start_coordinate`, `coordinate` |
| `scroll` | `coordinate` ? ; `scroll_direction` (`up`, `down`, `left`, `right`) ; `scroll_amount` en crans, 1 à 100 |
| `key` | `text` : `"Return"`, `"ctrl+s"`, `"alt+F4"` |
| `hold_key` | `text`, `duration` en secondes, 10 au plus |
| `type` | `text`, 10 000 caractères au plus |
| `wait` | `duration` en secondes, 10 au plus |

50 gestes au plus par demande et 30 secondes en tout. La suite est vérifiée en
entier avant le premier geste : une faute n'en laisse pas la moitié faite.
Quoi qu'il arrive, toute touche et tout bouton tenus sont relâchés à la fin.

## 5. La carte

Une carte Hublot est une carte à back-end ([back-end.md](back-end.md)) dont le
programme est le bureau de Binome :

```json
{
  "backend": {
    "hublot": { "depart": "foot", "paquets": ["gimp"] },
    "veille": 30
  },
  "tunnels": { "ecran": "complet" }
}
```

| Clé de `backend.hublot` | Rôle | Absente |
| --- | --- | --- |
| `depart` | la commande lancée à l'ouverture, 1 000 caractères au plus | `foot`, un terminal ; `""` : rien |
| `paquets` | des paquets Debian à ajouter, 50 au plus, avec l'accord de l'humain | aucun |

Les autres clés (`vie`, `veille`, `reseau`, `projet`, `machine`) sont celles de
tout back-end. Les changer rouvre le bureau. Le tunnel `ecran`, en `complet`, est
exigé.

Ce qui se règle sans rouvrir le bureau est dans l'état de la carte :

| Clé de l'état | Valeurs | Absente |
| --- | --- | --- |
| `taille` | `"1280x800"` : 320 à 3840 par 240 à 2160 | `1280x800` |
| `qualite` | celle du § 3 | `{ "mode": "auto" }` |
| `direct` | `demande` : quand l'humain le lance ; `visible` : dès que la carte se voit ; `agent` : aussi quand un agent s'en sert | `demande` |

Une valeur mal faite compte comme absente. Sans direct, la carte montre une image
fixe, reprise sur demande.

Poser la carte allume le bureau, la supprimer l'éteint. Il s'éteint aussi après
`veille` minutes sans que personne ne le regarde en direct, n'ait la main, ni
qu'un agent s'en serve. Son dossier personnel reste.

## 6. La page et le moteur

Le moteur est seul en face du bureau : il est la « page » du tunnel `ecran`.
Chaque carte affichée lui ouvre `GET /ws/hublot/{projet}/{carte}`. Il partage une
seule vidéo entre toutes, garde la main, et y fait passer les agents.

**Les trames binaires** sont les messages du § 2, tels quels, dans les deux sens.
Ceux qui agissent (`souris`, `bouton`, `molette`, `touche`, `texte`, `gestes`,
`lancer`) ne passent que de la page qui a la main ; les autres sont ignorés, ou
refusés par `5` s'ils portent un `id`. Regarder et capturer se font sans la main.
La taille et la qualité viennent de l'état de la carte, jamais d'une page. Une page
qui arrive reçoit d'abord la trame de texte `etat`, puis le dernier message `3` ;
la vidéo part d'une image clé.

**Les trames de texte** sont du JSON. Du moteur :

- `{ "type": "etat", "ouvert": true, "main": null, "attend": false,
  "agent": null }`, d'abord puis à chaque changement :
  - `ouvert` : le bureau est relié. À chaque passage à vrai, la page repart d'un
    flux neuf ; à faux, rien ne répond plus ;
  - `main` : `null`, `{ "sorte": "humain", "nom": "Ada", "moi": true }` (`moi` :
    cette page-ci) ou `{ "sorte": "agent", "id": "…" }` ;
  - `attend` : un agent attend que l'humain rende la main ;
  - `agent` : l'`id` de l'agent qui s'est servi du bureau depuis moins d'une
    minute, sinon `null`.
- `{ "type": "erreur", "texte": "…" }` : à montrer.

De la page :

- `{ "type": "main", "prendre": true, "nom": "Ada" }` : prendre la main, ou la
  rendre. L'humain passe devant un agent, et devant une autre page.

La carte affichée ne garde le bureau allumé que tant qu'elle le regarde en direct
ou qu'elle a la main. Le rallumer est `POST …/backend` avec `vue`, comme pour
toute carte.

## 7. Les outils des agents

| Outil | Rôle |
| --- | --- |
| `voir_bureau` | une image de l'écran, entière ou d'une zone |
| `agir_bureau` | une suite de gestes (§ 4), puis l'image d'après |
| `lancer_bureau` | ouvrir un programme, sans attendre sa fin |

`carte` ne se donne que s'il y a plusieurs bureaux dans le projet. Un bureau éteint
s'allume ; au bout de 100 secondes, l'outil dit où il en est, et l'agent réessaie.

Les points sont ceux de l'image entière : un écran de plus de 1 366 points est
réduit pour les modèles, et le moteur ramène leurs gestes à sa vraie taille.
`voir_bureau` et `agir_bureau` attendent que l'image se pose, 2 secondes au plus.

**Qui a la main** : un seul à la fois. L'humain passe devant tout le monde ; un
agent qui veut agir pendant ce temps le sait, et reçoit un message quand la main
est rendue. Un agent garde la main une minute après son dernier geste ; un autre
attend son tour jusque-là, mais peut regarder.

## 8. L'image et les essais

`conteneurs/hublot/Containerfile` fait l'image : Debian 13, labwc, Xwayland, le
terminal foot et des polices. Son programme,
`hublot-demarrer`, prend en arguments celui à ouvrir. Elle marche sans aucun droit, sous n'importe quel utilisateur, sans réseau et en lecture seule, avec un
`/tmp` et un dossier personnel en mémoire :

```sh
docker run --rm --init --cap-drop=ALL --security-opt=no-new-privileges \
  --read-only --network=none --tmpfs=/tmp:mode=1777 --tmpfs=/root \
  -v "$DOSSIER:/hublot:ro" -e HUBLOT_SOCKET=/hublot/prise \
  -e HUBLOT_TAILLE=1280x800 binome-hublot hublot-demarrer foot
```

Avec Podman, ou un Docker sans administrateur, les logiciels se croient
administrateurs : quelques-uns le signalent, et VLC refuse de partir. Avec un Docker
administrateur, ils ont ton numéro d'utilisateur ; s'il n'est pas 1000, ils font sans
D-Bus.

`hublot-ecran` a son propre `Cargo.toml`, hors de l'ensemble : le reste de Binome
n'a pas besoin de x264. `cargo test` y lance un vrai labwc et un vrai terminal ;
la CI le fait dans l'image (`--target essais`). Ce programme n'est pas muté : tout
ce qui se calcule est dans `binome-hublot`, qui l'est.

Mesuré en 1920 × 1080, sans carte graphique, netteté 25, sans plafond, en part
d'un cœur :

| | Processeur | Débit |
| --- | --- | --- |
| frappe | 15 % | 0,08 Mbit/s |
| défilement d'un texte | 30 % | 5,2 Mbit/s |
| vidéo, 30 images par seconde | 61 % | 5,1 Mbit/s |

D'une touche à son image dans la page : 9 à
12 ms pour une application Wayland, 16 à 30 ms pour une application X11, sur la
même machine. Un bureau ouvert sur un terminal prend environ 50 Mio.
