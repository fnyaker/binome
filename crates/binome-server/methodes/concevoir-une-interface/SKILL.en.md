---
name: concevoir-une-interface
description: 'Design or improve a screen, page or card that is pleasant to use.'
metadata:
  binome-mots: 'interface, écran, page, bouton, maquette, design, c''est moche, plus joli, ergonomie, menu, formulaire, mise en page, thème sombre, sur téléphone, site web, appli, tableau de bord, icônes, couleurs, UI, UX, plus intuitif, afficher, layout, make it look better, screen, dashboard, mobile'
---
1. Say who the screen is for and what they come to do. One main action, clearly
   visible; the rest more discreet.
2. Look at what exists: same components, same words, same colors as the rest of
   the project. In a Binome card, use the classes and tokens of `/binome.css`, and
   check whether a card template already does the job.
3. Plan for every state, not just the pretty one: empty, loading, in error, very
   long, very short.
4. Write labels that say what will happen (“Save recipe”), and errors that say what
   to do.
5. Check the keyboard, the contrast, a phone width (390 px) and both themes, light
   and dark.
6. Look at the actual result, as an image, and fix whatever feels off before
   showing it.

Avoid: putting everything in boxes, several bright colors at once, a setting or a
button that does nothing.
