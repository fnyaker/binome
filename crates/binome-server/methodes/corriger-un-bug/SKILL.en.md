---
name: corriger-un-bug
description: 'Fix a bug: reproduce it, find the cause, keep it from coming back.'
metadata:
  binome-mots: 'bug, ça marche pas, ça plante, erreur, message d''erreur, marche plus, fonctionne pas, crash, exception, cassé, régression, écran blanc, ça bloque, résultat bizarre, réparer, déboguer, depuis la mise à jour, avant ça marchait, ne répond pas, it''s broken, doesn''t work, error, fix, debug, stopped working, fails'
---
1. Reproduce it first. Note what was expected, what happens, and the steps. If you
   can’t, say so and ask for what’s missing.
2. Read the whole error message and the log before touching the code.
3. Write a test that fails for that very reason, when the project has tests.
4. Look for the cause, not the place where it shows: go back to the first wrong
   value. One hypothesis at a time, verified.
5. Fix the cause with the smallest change that is enough. Don’t take the
   opportunity to rework something else.
6. Run the test again, then the ones around it. Check whether the same mistake
   exists elsewhere.
7. Tell the person: the cause, the fix, what you checked, and what you couldn’t
   check.

Avoid: hiding the error, removing or weakening a test, announcing “fixed” without
having seen it work.
