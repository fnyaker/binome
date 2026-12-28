---
name: corriger-un-bug
description: 'Corriger un bug : le reproduire, trouver la cause, l''empêcher de revenir.'
metadata:
  binome-mots: 'bug, ça marche pas, ça plante, erreur, message d''erreur, marche plus, fonctionne pas, crash, exception, cassé, régression, écran blanc, ça bloque, résultat bizarre, réparer, déboguer, depuis la mise à jour, avant ça marchait, ne répond pas, it''s broken, doesn''t work, error, fix, debug, stopped working, fails'
---
1. Reproduis-le d'abord. Note ce qui était attendu, ce qui se passe, et les
   étapes. Si tu n'y arrives pas, dis-le et demande ce qui manque.
2. Lis le message d'erreur et le journal en entier avant de toucher au code.
3. Écris un test qui échoue pour cette raison-là, quand le projet a des tests.
4. Cherche la cause, pas l'endroit où ça se voit : remonte jusqu'à la première
   valeur fausse. Une seule hypothèse à la fois, vérifiée.
5. Corrige la cause par le plus petit changement qui suffit. Ne profite pas du
   passage pour remanier autre chose.
6. Relance le test, puis ceux d'à côté. Cherche si la même erreur existe ailleurs.
7. Dis à la personne : la cause, la correction, ce que tu as vérifié, et ce que
   tu n'as pas pu vérifier.

À éviter : masquer l'erreur, retirer ou affaiblir un test, annoncer « corrigé »
sans l'avoir vu marcher.
