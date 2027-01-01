# Thème de Binome

Binome prend le langage visuel « Sillon » du guide UI/UX de Maître
(dépôt `fnyaker/UI-UX-Guidelines`, fichiers `visual/*.md` et
`reference/neezer-tokens.md`), adapté à un espace de travail : un fond d'encre
chaude, un seul accent citron vert, des pilules, des cartes à 20 px, trois
voix typographiques. Les ids de règles cités (COL, TYP, SHP, MOT) sont ceux du
guide.

## Les fichiers

| Fichier | Rôle |
| --- | --- |
| `web/src/theme/jetons.css` | **Le seul fichier de jetons.** Palettes Encre et Papier, rôles, verre, formes, espacement, typographie, mouvement, plans d'empilement. Seul endroit où une couleur, une durée ou un z-index s'écrit en dur. |
| `web/src/theme/polices.css` | Les trois polices, embarquées (woff2 variables des paquets `@fontsource-variable`, licence SIL OFL 1.1, latin et latin étendu). |
| `web/src/theme/composants.css` | Composants de base, communs à l'interface et aux cartes (voir plus bas). Rangés dans la couche CSS `binome` : tout style sans couche les remplace. |
| `web/src/theme/binome.css` | Les trois réunis. L'interface la charge (`index.html`) ; la construction la sert aussi telle quelle à **`/binome.css`**, pour les cartes HTML. |
| `web/src/theme/jetons.ts` | Lit `jetons.css` tel quel (hex, `var()`, `light-dark()`, `color-mix()`), calcule luminance et contrastes WCAG, corrige un accent propre. |
| `web/src/theme/accent.ts` | Pose sur `<html>` l'accent du projet ouvert, sinon celui de l'application. |
| `web/src/styles.css` | Ce que tous les écrans partagent (fenêtres, champs, vue étroite), en jetons seulement. |
| `web/src/projet.css` | L'accueil et la page d'un projet : colonnes, barre latérale, arrêt d'urgence, conversation. |
| `web/src/canevas.css` | Le canevas : barre du haut, dock d'outils, zoom, cartes. |
| `web/src/palette.css` | La palette (Ctrl+K) et le bouton « Chercher ». |
| `web/src/temps.css` | La ligne du temps et le canevas passé. |
| `web/src/flux.css` | Les flux de travail : liste, dessin, panneau d'une étape, suivi, questions. |
| `web/src/reglages.css` | Les fenêtres de réglages, le journal d'audit et le sélecteur de dossier, en jetons seulement. |

Trois pièces communes, à reprendre plutôt que d'en refaire :
`components/Icone.tsx` (le seul jeu d'icônes ; un bouton à icône seule porte un
`aria-label`), `components/Modal.tsx` (toute fenêtre : focus gardé dedans, puis
rendu à la fermeture ; ce n'est pas un `<dialog>`, qui rendrait l'arrêt
d'urgence inerte) et `components/Rubriques.tsx` (des réglages rangés en
rubriques, avec recherche).

## Thèmes

Chaque rôle vaut `light-dark(<Papier>, <Encre>)` ; c'est `color-scheme` qui
choisit. Le réglage `theme` (application) propose :

| Valeur | Effet | Ancienne valeur encore lue |
| --- | --- | --- |
| `system` (défaut) | suit le système : Encre en sombre, Papier en clair (COL-11) | — |
| `encre` | Encre, sombre, `data-theme="encre"` sur `<html>` | `dark` |
| `papier` | Papier, clair, `data-theme="papier"` | `light` |

Le thème choisi est aussi gardé dans le navigateur (`localStorage`,
`binome.theme`) et posé dès le chargement, avant la réponse du moteur.

## Jetons repris

| Jetons | Règles | Adaptation à Binome |
| --- | --- | --- |
| `ground`, `surface-1`, `surface-2`, `line`, `line-strong`, `text`, `text-dim` | COL-01, COL-05 | valeurs du guide ; `line-strong` ajouté pour les bords de contrôle (≥ 3:1) |
| `accent-surface`, `on-accent`, `accent-ink`, `button-surface`, `on-button` | COL-02, COL-03 | un seul accent, le citron vert ; en Papier son encre est celle du texte et le bouton principal est à l'encre |
| `danger`, `warning`, `success` et leurs `on-` | COL-08 | politique « à jetons » : une valeur par rôle et par thème, toujours doublée d'un mot ou d'un glyphe |
| `presence-1` à `presence-8` | COL-02, COL-06 | couleurs des acteurs (humains, agents), **en pastille seulement**, jamais en surface ni en texte ; `actorColor()` renvoie `var(--presence-n)` |
| `serie-1` à `serie-8` | COL-06 | les séries d'un graphique et les couches d'un plan, dans cet ordre, sans jamais y revenir : une neuvième série n'est pas montrée. Voisines distinctes pour les daltoniens. En Papier quatre sont pâles : un graphique a toujours une légende et une vue en table |
| `scrim`, `shadow-1`, `shadow-2` | COL-10, SHP-05 | indépendants de l'accent |
| `glass-1`, `glass-2`, `glass-3`, `glass-thick`, `blur-2`, `blur-3`, `glass-beam`, `glass-rim` | SHP-06 à SHP-09 | voir « Verre » |
| `radius-*` (pilule 999, carte 20, couverture 12, champ 10, menu 12, dialogue 24) | SHP-01 | les éléments du canevas sont des cartes à 20 px |
| `space-2` à `space-32` | SHP-02 | échelle 2 · 4 · 8 · 12 · 16 · 24 · 32 |
| `font-display`, `font-ui`, `font-mono`, `size-11` à `size-44` | TYP-01 à TYP-08 | Bricolage Grotesque (titres), Instrument Sans (interface), JetBrains Mono (ids, coordonnées, zoom, heures, compteurs, étiquettes en capitales) |
| `echelle-texte` | — | la taille du texte choisie sur cet appareil, qui multiplie `size-*` ([telephone.md](telephone.md)) |
| `duration-*`, `ease-*`, `move*`, `scale-*` | MOT | 90 à 320 ms ; pas d'animation de déplacement ni de zoom du canevas |
| `z-cursor`, `z-menu`, `z-notice`, `z-dialog`, `z-urgence` | SHP-15 | une échelle nommée ; `z-urgence` garde l'arrêt d'urgence au-dessus des dialogues |

### Verre

| Niveau | Où | Remplissage | Flou |
| --- | --- | --- | --- |
| 1 | cartes du canevas, colonnes (barre latérale, fil, document) | 64 % de la surface **sur le fond, opaque** | aucun |
| 2 | menus (mentions), bandeaux | 92 % de la surface | 14 px |
| 3 | dialogues, sur leur voile | 92 % de la surface | 22 px |
| épais | barre d'outils du canevas | 93 % | aucun |

Deux écarts au guide, mesurés par `theme/jetons.test.ts` : le niveau 1 est
opaque, car les cartes du canevas se chevauchent et sont nombreuses (SHP-07) ;
les niveaux 2 et 3 sont à 92 % et non 78 %, car à 78 % le texte atténué tombe à
4:1 au-dessus d'un texte clair ou de l'accent. Avec « transparence réduite »,
tout le verre redevient une surface pleine (SHP-09).

### Mouvement

Transform et opacité seulement (MOT-01) ; dialogue : opacité + échelle 0,97 ;
menu : opacité + 4 px + échelle 0,96 ; voile : opacité de son propre fond
(MOT-08) ; pression des boutons 0,96 en 90 ms (MOT-17). Avec « mouvement
réduit », durées plafonnées à 140 ms, ni déplacement ni échelle (MOT-15).

## Accent propre

Un accent par projet (réglages du projet), ou pour toute l'application
(réglages) ; aucun par défaut. Le projet ouvert l'emporte sur l'application,
qui l'emporte sur le citron vert. Seule forme acceptée, par le moteur comme par
l'interface : `#rrggbb` (la valeur finit dans une variable CSS).

Correction (COL-04, COL-22), fonction pure `corrigerAccent` :

- la face surface est la couleur choisie ;
- le texte posé dessus est l'encre sombre ou la crème claire, la plus contrastée ;
- la face encre est calculée pour chaque thème jusqu'à 4,5:1 sur `ground`,
  `surface-1` et `surface-2` : on multiplie les canaux (la teinte reste), et en
  Encre, si un canal mort l'empêche, on mélange vers le blanc par pas de 5 % ;
- quand l'encre a été corrigée, les réglages l'écrivent sous le choix
  (« Encre corrigée à 4,5:1 : #… »).

## Pour les cartes HTML

`/binome.css` apporte polices, jetons et composants. Une carte en HTML simple
est déjà dans le thème : boutons, champs, listes déroulantes, tableaux, liens.
Classes en plus :

| Classe | Composant |
| --- | --- |
| `button.primaire`, `button.danger`, `button.discret` | bouton principal, destructif, sans cadre |
| `.puce`, `.puce[aria-pressed="true"]` | puce ; choisie = remplie et cochée |
| `.onglets` + enfants `[aria-selected="true"]` | onglets en pilules |
| `.etiquette` | étiquette mono en capitales |
| `.mono` | données (ids, durées, compteurs), chiffres tabulaires |
| `.carte`, `.menu`, `.dialogue` | verre niveau 1, 2, 3 |
| `.vide` | état vide, avec le sillon |
| `.erreur` | état d'erreur : glyphe, titre, cause, un bouton « Réessayer » |

Chaque carte HTML/JS charge `/binome.css` et reçoit `data-theme` (et
l'accent propre du projet) de l'interface, sans se recharger quand le thème
change ; `binome.theme.couleur("accent-surface")` donne la valeur calculée
d'un jeton pour Chart.js ou D3. Une carte qui écrit ses propres couleurs reste
possible : le moteur la signale (« Couleurs propres » dans son en-tête, et à
l'agent). Voir [cartes.md](cartes.md) § 9.

Un agent ne peut pas ouvrir cette feuille : l'outil `guide_theme` lui en donne les
classes et les jetons, lus dans `jetons.css` (`crates/binome-server/src/cartes/theme.rs`).

## Tests

- `web/src/couleurs-en-dur.test.ts` refuse, hors de `jetons.css`, toute couleur
  écrite en dur (hexadécimal, `rgb()`, `hsl()`, `oklch()`…, noms de couleurs)
  dans le CSS et le code TS/TSX de `web/src`, ainsi que les durées et z-index
  en dur dans le CSS.
- `web/src/theme/jetons.test.ts` calcule les contrastes des deux thèmes :
  textes à 4,5:1 sur chaque surface et sur le verre au pire de ce qu'il couvre,
  bords de contrôle, anneau de focus et pastilles à 3:1, texte des surfaces
  pleines à 4,5:1 ; et la correction d'accent sur des couleurs extrêmes.
- Toute la suite Playwright tourne deux fois, navigateur sombre (Encre) et
  clair (Papier) ; `e2e/theme.spec.ts` bascule de thème et lit le fond calculé,
  vérifie les polices embarquées, `/binome.css` et l'accent d'un projet.

## Ce qui n'est pas repris

- Le thème **Pochette** et le fond teint par la pochette (COL-20 à COL-27),
  propres à un lecteur de musique.
- Les gabarits de mise en page du lecteur (barre de lecture, file d'attente,
  barre d'onglets du téléphone).
- Un niveau de mouvement « éco » réglable dans Binome (MOT-15) : seul le réglage
  du système est suivi pour l'instant.
