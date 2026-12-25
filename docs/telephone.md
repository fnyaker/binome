# Binome sur téléphone

La même application web que sur le PC, mise en page pour un petit écran et installable sur l'écran d'accueil. L'accès depuis le téléphone (HTTPS, association de l'appareil) est décrit dans [acces-distant.md](acces-distant.md).

## La vue étroite

Elle s'applique jusqu'à 760 px de large, et à un téléphone couché (moins de 500 px de haut, au doigt). `web/src/ecran.ts` est le seul endroit qui la définit : le code lit `etroite()`, les styles l'attribut `data-vue="etroite"` de `<html>`.

Un projet montre une vue à la fois, choisie dans la barre du bas :

| Vue | Ce qu'elle montre |
| --- | --- |
| Fil | la conversation ; le brouillon survit au passage par une autre vue |
| Cartes | les éléments du canevas en liste, de haut en bas ; une carte s'ouvre en plein écran, avec Retour, précédente et suivante ; un sous-canevas s'ouvre à la place de la liste |
| Canevas | la vue d'ensemble |

- Le bouton en haut à gauche ouvre le panneau du projet : agents, canevas, documents, réglages, journal.
- Le bouton retour du navigateur ferme la carte, le document ou le panneau ouvert (`web/src/couche.ts`). Il ne ferme pas les fenêtres de réglages : elles ont leur bouton Fermer, toujours visible.
- Les demandes d'autorisation s'affichent au-dessus de la barre du bas, dans chaque vue. L'arrêt d'urgence est au bout de cette barre ; « Toute l'application » vient avec son compte rendu, ou depuis la liste des projets.
- Dans les fenêtres, un tableau trop large défile dans son cadre.

- « Dicter » est un gros bouton au pouce : appuyer pour ouvrir et fermer le micro, ou maintenir pour parler. Réseau coupé, la dictée attend sur l'appareil ([voix.md](voix.md)).

## Les gestes sur le canevas

Ils valent pour tout écran tactile, tablette comprise (`web/src/gestes.ts`).

| Geste | Effet | Sans geste |
| --- | --- | --- |
| Un doigt | déplace la vue, même parti d'un élément | « Tout voir » |
| Deux doigts | zoome | boutons + et − |
| Un appui | choisit l'élément ; ses champs et ses boutons ne répondent qu'ensuite | |
| Un appui long, puis glisser | déplace l'élément | « Déplacer », qui montre aussi le coin pour redimensionner |

Une carte HTML ne répond pas au doigt dans le canevas, pour que la vue puisse glisser par-dessus : « Ouvrir » (téléphone) ou « Agrandir » (tablette) lui rend la main. « Annuler » et « Rétablir » remplacent Ctrl+Z.

## Réglages de cet appareil

Réglages, « Cet appareil » : la taille du texte (quatre tailles) et la vue ouverte au départ sur téléphone. Ils restent dans le navigateur (`localStorage`, `binome.appareil`) et ne partent jamais au moteur (`web/src/appareil.ts`). La taille multiplie les tailles de texte du thème (`--echelle-texte`) ; le contenu des cartes HTML ne la suit pas.

## Être prévenu

Réglages, « Cet appareil », « Me prévenir quand un agent a fini ou attend mon accord » : éteint par défaut, et propre à cet appareil. Le navigateur demande sa permission à ce moment-là seulement. Une notification du système part quand un agent finit, s'arrête sur une erreur, doit se reconnecter ou attend une autorisation, **et** que la page n'est pas regardée ; la toucher ramène à Binome. Elle nomme le projet et l'agent, jamais un message ni une commande. Les sous-agents qui finissent n'en envoient pas (`web/src/notifications.ts`).

Binome doit rester ouvert dans un onglet : rien ne passe par un service de notifications d'Internet.

## Installer

Dans une page sécurisée (HTTPS, ou `localhost` sur le PC) : menu du navigateur, « Installer l'application » (Android) ou Partager, « Sur l'écran d'accueil » (iOS).

Le service worker (`web/public/sw.js`) montre aussi les notifications. Il ne garde que la page « Le PC est injoignable » et la feuille du thème. Il les montre quand le réseau manque, ou quand le relais répond 502 à 504 à la place du PC. Les données, les API et les scripts ne passent jamais par lui, et rien ne vient du cache tant que le moteur répond. La page réessaie seule, toutes les 3 secondes et au retour du réseau.

Les icônes viennent de `web/icones/icone.svg` et des jetons du thème : `cd web && node icones/generer.mjs` les redessine.

## Limites

- Essayé dans un Chromium qui simule un téléphone (390 × 844 et 360 × 740), **pas sur un vrai téléphone** : restent à voir le clavier virtuel, les encoches, la vibration de l'appui long, l'installation, et tout Safari sur iOS.
- Safari ignore `interactive-widget` : le clavier y couvre la page, que Safari fait défiler jusqu'au champ.
- Dans le kanban étroit, une tâche se glisse au doigt ; pour faire défiler, poser le doigt à côté des tâches.
- La couleur de la barre du système suit le thème du téléphone, pas un thème imposé dans les Réglages.
