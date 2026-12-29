# Conduire un agent

Trois gestes pour garder la main sur un agent sans l'arrêter ni tout
recommencer : le corriger en route, lui demander un plan, et repartir d'un
ancien message.

## 1. Corriger en route

Un message envoyé à un agent au travail attend la fin de son tour. Avec
« Corriger » (ou Ctrl+Entrée), l'agent s'interrompt, puis reprend aussitôt avec
ce message.

- Protocole : `say` avec `now: true`.
- La session reste la même : l'agent garde tout ce qu'il a lu et fait. Ce qui
  l'attendait déjà part avec la correction, précédé d'une phrase qui lui dit de
  reprendre là où il en est.
- Seuls ceux qui reçoivent le message s'interrompent, et seulement dans ce fil.
- Une demande d'autorisation en attente tombe : la correction y répond.
- Celui qui attendait la réponse interrompue reçoit la suivante.
- Une étape de flux va à son terme : le message attend.

Certains harness savent aussi insérer un message sans s'interrompre
(`_session/steering`). Binome ne s'en sert pas : interrompre marche avec tous,
et la correction est lue tout de suite, pas au prochain outil.

## 2. Mode plan

Le bouton « Plan », au-dessus du champ, vaut pour le fil affiché. Tant qu'il est enfoncé,
l'agent répond par un plan et ne change rien. « Réaliser ce plan » le relâche et
demande à l'agent de s'y mettre ; écrire autre chose fait revoir le plan.

- Protocole : `say` avec `plan: true`. Si plusieurs messages partent ensemble,
  le dernier de l'humain décide.
- Quand le harness a un mode plan (valeur `plan` d'une option de session `mode`
  ou `collaboration_mode`, ou de l'ancienne liste `modes`), Binome l'y met pour
  ce tour, puis le ramène à son mode d'ordinaire. C'est le cas de Claude Code,
  Codex et opencode. Sinon, la consigne suffit.
- Un harness qui demande à quitter ce mode rend son plan : Binome l'écrit dans la
  réponse et refuse la sortie. L'accord se donne dans Binome, de la même façon
  pour tous.
- Pendant un plan, Binome refuse ses outils qui changent le projet ou mettent un
  autre agent au travail, et toute demande du harness pour écrire, déplacer ou
  supprimer. Le reste, une commande par exemple, demande l'accord de l'humain,
  même si ses accords sont automatiques.
- Un service relié ([services-relies.md](services-relies.md)) ne sert alors qu'à
  lire, même quand l'humain y permet l'écriture.
- Un plan qui nomme un autre agent ne le réveille pas, et les flux de fin de tour
  ne le jugent pas.

Limite : un harness sans mode plan, qui écrit sans rien demander, n'est retenu
que par la consigne.

## 3. Repartir d'un ancien message

« Repartir d'ici », au bout du nom de l'auteur, ouvre un nouveau fil avec les
mêmes agents et les mêmes réglages (dans le fil principal : l'auteur de la
réponse, ou ceux à qui l'humain écrivait).

- Protocole : `fork { message }`.
- Les 50 messages d'avant, au plus, y sont recopiés. Une réponse d'agent y est
  aussi ; un message de l'humain revient dans le champ, à réécrire.
- Personne ne se réveille. Au premier message, l'agent reçoit cette conversation
  (60 messages et 40 000 caractères au plus, les plus récents), et rien de ce qui
  l'a suivie. Une session fermée au repos reprend un fil de la même façon.
- L'ancien fil ne bouge pas. Les fichiers non plus : seule la conversation repart
  de là. Pour revenir à d'anciens fichiers, voir la carte Code.

## 4. Les options de chaque agent

En plus du modèle et de l'effort, les réglages d'un agent montrent toutes les
autres options à choix que son harness annonce : mode d'autorisation, vitesse…
Le champ `options` de l'agent garde celles qu'il change (`{ "mode": "default" }`).
Une valeur que le harness ne propose pas est ignorée. Le mode plan n'y est pas :
il se demande message par message.
