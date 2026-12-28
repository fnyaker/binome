# Hublot : l'écran d'un bureau en conteneur

Hublot est la carte qui montre un petit bureau Linux, dans son conteneur. Ce
document décrit les trois morceaux qui ne dépendent pas du reste de Binome :

| Morceau | Où | Rôle |
| --- | --- | --- |
| `binome-hublot` | `crates/binome-hublot` | le calcul, sans écran ni réseau : messages, qualité, touches, gestes |
| `hublot-ecran` | `conteneurs/hublot` | le programme du conteneur : capture, vidéo, souris et clavier |
| la page | `web/src/hublot` | décoder, dessiner, envoyer les gestes |

La carte, ses réglages, les outils des agents et le lancement du conteneur
s'ajouteront sur le socle des cartes (partie back-end et tunnel). Rien ici ne
s'affiche encore dans Binome.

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
| `arreter` | plus personne ne regarde |
| `cle` | une image clé, après une erreur de décodage ; en JPEG, toutes les bandes |
| `recu` | `numero` de la dernière image dessinée, `octets` reçus et `ms` écoulées depuis le `recu` d'avant ; toutes les 250 ms tant que des images arrivent |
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
