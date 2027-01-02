# Recettes et aperçu

Un projet nomme ses commandes une fois (`tester`, `montrer`…). Les agents et
l'humain les lancent par leur nom, l'agent lit une sortie courte, et
l'application tourne dans une carte **Aperçu** qui suit chaque changement.

## 1. Le fichier des recettes

`.binome/recettes.json`, dans le dossier de travail : il se versionne avec le
projet.

```json
{
  "version": 1,
  "outils": ["rust"],
  "paquets": ["libssl-dev"],
  "recettes": {
    "tester": { "commande": "cargo test", "description": "Toute la suite" },
    "montrer": { "commande": "npm run dev -- --port $PORT", "dossier": "web", "serveur": true, "recharge": "chaud" }
  }
}
```

| Clé d'une recette | Sens | Défaut |
| --- | --- | --- |
| `commande` | donnée à `sh -c` | obligatoire |
| `description` | montrée à la place de la commande | vide |
| `dossier` | où elle se lance, dans le dossier de travail | sa racine |
| `delai` | secondes avant l'arrêt ; pour un serveur, le temps qu'il a pour répondre | 600 |
| `serveur` | sert une application web sur `$PORT` et ne finit pas | non |
| `port` | un port fixe, si l'application n'écoute pas `$PORT` | `$PORT` |
| `recharge` | `relance` (Binome relance la commande), `chaud` (l'outil recharge lui-même) ou `main` | `relance` |
| `ecran` | ouvre une fenêtre au lieu de servir une page (§ 4) | non |
| `compose`, `service` | lance les services d'un fichier Compose (voir [services.md](services.md)) | |
| `surveille` | motifs des fichiers qui relancent | tout, sauf ce qui se fabrique (`target`, `node_modules`, `dist`…) |

Les noms sont libres (minuscules, chiffres, tirets). Ceux que Binome propose :
`lancer`, `construire`, `verifier`, `tester`, `montrer`, `deployer`. Trois ont un
sens pour lui : `montrer` est la recette d'une carte Aperçu neuve, `deployer`
demande toujours l'accord d'un « push » (voir § 3), et `donnees` remplit les
données d'essai (voir [services.md](services.md) § 3).

`outils` (`rust`, `c`, `just`) et `paquets` (Debian) s'ajoutent à l'image des
recettes, qui a déjà Node, Python et Git. Elle est commune à tous les agents et
se reconstruit quand ces listes changent.

Sans fichier, Binome le propose d'après `Cargo.toml`, `package.json`, le
`justfile`, le `Makefile`, un fichier Compose, un livre mdBook, une application
Trunk ([rust.md](rust.md) § 6), un petit serveur Node ou Python
(`server.js`, `app.py`… avec le port qu'il écrit en dur) ou une page
`index.html`. S'il n'y a rien à la racine, il cherche dans les sous-dossiers,
sur deux niveaux. L'humain l'accepte d'un bouton dans la carte Aperçu, ou donne
sa commande ; un agent reçoit la proposition de `lister_recettes` et l'écrit
lui-même. Un fichier d'une version plus récente est refusé avec un
message, jamais modifié.

## 2. Où elles tournent

Dans un conteneur, aux réglages de l'agent qui lance (ceux du projet pour
l'humain) : même moteur, même filtre du réseau, mêmes limites, mêmes dossiers
supplémentaires et mêmes secrets (voir [conteneurs.md](conteneurs.md) et
[securite.md](securite.md)). `/root` est un dossier gardé d'un lancement à
l'autre (`<projets>/.conteneurs/caches/<projet>`) : ce que Cargo ou npm
téléchargent n'est pas retéléchargé. Il est effacé avec le projet.

Conteneurs coupés : sur le PC, dans le dossier de travail.

Une recette qui n'est pas un serveur a une priorité basse (`nice -n 10`), pour
que le PC reste fluide. Une seule exécution à la fois sous un même nom. L'arrêt
(bouton, délai, arrêt d'urgence, archivage, fin de Binome) tue la commande et tout
ce qu'elle a lancé, puis retire son conteneur.

## 3. Ce que voient les agents

| Outil | Rôle |
| --- | --- |
| `lister_recettes` | les recettes et leur état, ou une proposition |
| `lancer_recette` | lance, attend (45 s par défaut, `attendre` jusqu'à 600) et rend le résultat avec les erreurs utiles ; plus long, l'agent reprend la main et un message lui dit la fin |
| `lire_journal` | la fin du journal complet, avec un filtre |
| `arreter_recette` | arrête, serveur compris |
| `capturer_apercu` | l'image de l'application, sa console et ses erreurs (`taille`, `chemin`, `attendre`) |
| `demander_avis` | montre une version : demande l'avis de l'humain sur l'aperçu, avec une `question` (§ 5), et fait partir les tests complets (§ 6) |
| `tester_version` | relance les tests complets de la dernière version montrée, après une correction (§ 6) |
| `deployer`, `remettre_donnees` | les services du projet et leurs données d'essai (voir [services.md](services.md)) |

Le résultat court garde les blocs d'erreur des outils courants (rustc, tsc, gcc,
Python, npm, Vitest, Playwright…), chacun une fois, ou à défaut la fin de la
sortie. Le journal complet reste en mémoire (4 Mio par recette, la fin). Les
valeurs du coffre y sont masquées.

**Accords.** En conteneur, une recette ne peut rien de plus que l'agent : pas de
demande. Sur le PC, chaque lancement par un agent passe par l'approbation
« Autorisation du harness », avec la commande en clair ; `deployer` passe par
« Push Git » partout. Une relance automatique sur le PC ne reprend que la
commande acceptée : si la recette a changé, elle attend un nouveau lancement.

`capturer_apercu` se sert du même navigateur que les autres outils
([navigateur.md](navigateur.md) § 6), sans fenêtre et avec un profil jetable. S'il
n'y en a aucun, l'outil le dit et rien d'autre ne change.

## 4. La carte Aperçu

Modèle « Aperçu » de la bibliothèque (ou `creer_carte { modele: "apercu" }`),
paramètre `recette`. Son manifeste porte `apercu: "<recette>"` ; l'interface la
dessine elle-même. Tant que rien ne répond, elle dit où on en est et quoi faire :

| Ce qui se passe | Ce que la carte propose |
| --- | --- |
| rien de reconnu | demander à l'agent, ou donner une commande |
| une application reconnue, ou plusieurs en sous-dossiers | la montrer d'un bouton, ou une autre commande |
| elle démarre | ce qu'elle écrit, et « Montrer le port … » si elle en annonce un autre que `$PORT` |
| elle a échoué ou s'est arrêtée | la raison, relancer, demander à l'agent de corriger, changer la commande |
| `recettes.json` illisible | l'erreur, et demander à l'agent de corriger |

Un `port` fixe déjà pris par un autre programme est un échec dit clairement : la
carte ne montre jamais l'application de quelqu'un d'autre.

- **Tailles** : ordinateur (au moins 1280 de large), tablette (820×1180),
  téléphone (390×844), réduites à la place de la carte.
- **Une nouvelle version** démarre à côté de l'ancienne et ne la remplace que
  lorsqu'elle répond. Si elle échoue, la dernière qui marche reste montrée, avec
  l'erreur au-dessus. Avec `port`, une seule version peut tourner : l'ancienne
  s'arrête d'abord.
- **Relance** : 300 ms de calme après un changement ; un fichier réécrit à
  l'identique ne compte pas ; 20 relances par minute au plus, pour une recette
  qui réécrirait ses propres fichiers.
- « Recettes » les liste toutes, avec leur état, leur journal et de quoi les
  lancer. « Ouvrir » montre l'application dans un onglet.

### Applications à fenêtre

Une recette avec `"ecran": true` ouvre une vraie fenêtre (GTK, Qt, SDL, un
jeu…) au lieu d'une page. Le réglage « Applications à fenêtre » (`graphicApps`,
rubrique « Sécurité et conteneurs », application, projet ou agent) dit où :

| Valeur | Où elle s'ouvre |
| --- | --- |
| `card` (défaut) | dans la carte : un écran à elle, dans son conteneur. Souris, clavier et taille la suivent ; elle ne voit rien du bureau |
| `desktop` | sur le bureau du PC, par Wayland, avec le son et le processeur graphique |
| `desktopX11` | de même, X11 compris : elle peut alors observer les autres fenêtres et leur clavier. C'est un choix à part |

Le bureau n'est ouvert à un conteneur que par ce réglage de l'humain. L'écran de
la carte est joint par une socket privée, sans port ni mot de passe ; un clic
dans l'image lui donne le clavier. Sur téléphone, « Clavier » ouvre celui de
l'appareil. `capturer_apercu` montre cet écran à l'agent.

La carte dit clairement qu'aucune fenêtre ne s'est ouverte, que l'application
s'est arrêtée sur une erreur (avec la fin de son journal) ou qu'il manque des paquets. En
conteneur, l'écran est dans l'image dès qu'une recette en demande un ; sans
conteneur, l'application a déjà les droits du compte, et son écran demande sur
le PC `tigervnc-standalone-server`, `openbox` et `x11-utils`. Une bibliothèque
propre à l'application se met dans `paquets`. Une fenêtre que l'humain ferme
n'est pas une erreur : la recette est « Arrêtée ».

## 5. L'avis de l'humain

Sous l'application, l'humain répond d'un geste :

- **Bon** ;
- **À changer** : un texte, et une capture de l'aperçu d'un clic ;
- **Annuler ce changement**, après confirmation.

L'avis part dans le fil comme un message de l'humain, à l'agent qui l'a demandé,
sinon à celui qui a lancé l'application, sinon à l'agent par défaut. La carte dit
qu'il est transmis, puis ce que l'agent en fait, en direct, comme le fil.

Un agent le demande avec `demander_avis` : la carte affiche sa question (posée
sur le canevas si elle n'y est pas), et il finit son tour ; la réponse le
réveille. Où que soit la carte, « … attend ton avis » reste au-dessus du champ
de message (au-dessus des vues sur téléphone) avec « Voir l'aperçu », qui y
mène. La conversation repliée le compte dans sa pastille, et une notification
système prévient si elles sont allumées et que Binome n'est pas sous les yeux.

« Annuler ce changement » remet les fichiers comme avant le dernier tour de l'agent, d'après
leurs versions (voir [code.md](code.md) § 2), puis lui dit lesquels, et lesquels il doit
remettre lui-même parce qu'ils ont changé depuis. Sans version de ce tour (rien de changé,
versions coupées), il **demande à l'agent** de défaire ce qu'il a fait.

## 6. Montrer d'abord, tester ensuite

L'agent montre une version dès que l'essentiel marche ; les tests complets
tournent derrière, pendant que l'humain regarde. Le chemin d'une version :

1. L'agent appelle `demander_avis`. Binome garde la version : sa question, son
   image, et bientôt l'avis et le résultat des tests.
2. Binome lance la recette `tester` sur une **copie figée** du dossier de
   travail : l'agent peut continuer d'écrire, les tests voient la version
   montrée. La copie est refaite à chaque fois, en ne reprenant que ce qui a
   changé, et garde ce que la compilation a produit.
3. **À changer** ou **Annuler** : les tests s'arrêtent, l'agent reçoit l'avis.
   Les tests déjà écrits restent dans le projet.
4. **Bon** et tests réussis : « Prête à commiter », dans la carte et pour
   l'agent. Si les tests échouent, l'agent reçoit les erreurs et corrige ; il
   relance avec `tester_version`, sans redemander un avis si rien de visible n'a
   changé.

Dans le fil, ce que Binome écrit alors à l'agent se résume à sa première phrase ;
la suite se déplie.

La carte montre l'état des tests sous l'application, avec de quoi les lancer,
les arrêter et lire leur journal. « Versions » liste les 30 dernières, avec leur
image et l'avis donné ; un clic sur l'image la compare à la dernière version
trouvée bonne, sinon à celle d'avant.

**Variantes.** Quand l'humain veut choisir, l'agent en montre deux ou trois d'un
coup : `demander_avis` avec `variantes`, une page de l'application pour chacune
(`/?variante=b`). La carte les met côte à côte ; un clic sur l'image l'essaie en
grand, « Garder » choisit. L'agent retire les autres, puis montre le résultat :
c'est lui qui est testé, pas les variantes.

Un flux de travail peut s'y ajouter : le déclencheur « Un agent montre une
version » (voir [flux.md](flux.md) § 4) le lance à côté des tests, par exemple
pour qu'un autre agent relise ou complète. Il s'arrête avec eux, et l'agent ne
peut pas pousser tant qu'il travaille.

**Les plus utiles d'abord.** Une recette `tester-vite` passe avant `tester`, et
arrête tout si elle échoue. Elle lit dans `$FICHIERS` les fichiers de code
changés depuis le dernier commit, un par ligne (vide sans dépôt Git), par
exemple `npx vitest related --run $FICHIERS`. Les deux se lancent dans le même
dossier. Pour les tests très longs, un flux à heure fixe (voir
[flux.md](flux.md)) les lance la nuit.

Un projet sans recette `tester` le dit dans la carte. Sur le PC, sans accord
donné d'avance (« Autorisation du harness »), la commande attend l'accord de
l'humain dans la carte. L'agent ne peut pas pousser tant que ces tests tournent,
ou s'ils ont échoué.

| Réglage (application, puis projet) | Défaut | Effet |
| --- | --- | --- |
| Montrer une version avant tous les tests (`previewFirst`) | oui | la consigne de l'agent le lui demande ; un projet qui écrit ses tests avant le code garde sa règle |
| Tests complets d'une version montrée (`previewTests`) | dès qu'elle est montrée | ou quand elle est trouvée bonne, ou jamais |
| Versions montrées en attente (`previewPending`) | 1 | 1 à 10 ; en dessous, l'agent peut commencer la suite sans attendre. Un avis vaut pour toutes celles qui attendent. Au-delà, la nouvelle remplace la dernière |

Les versions sont dans `apercus/` du dossier du projet, la copie figée dans
`.epreuves/` à côté des projets. La copie laisse de côté `.git`, les caches et
tout dossier marqué `CACHEDIR.TAG`, ne suit aucun lien, et s'arrête à 500 000
fichiers, 5 Gio ou 64 dossiers l'un dans l'autre : les tests ne partent alors
pas, et la carte dit pourquoi.

## 7. Isolement

L'application vit sur sa propre origine,
`http://apercu-<billet>.localhost:<port des cartes>/` : le billet est tiré au
hasard à chaque démarrage du moteur. Elle a donc ses cookies et son stockage à
elle, et ne voit ni Binome, ni les cartes, ni un autre aperçu. Le moteur relaie
HTTP et WebSocket (le rechargement à chaud passe) ; en réseau filtré, le
conteneur n'a pas de réseau et le relais entre par une socket Unix. Le conteneur
écrit dans le dossier de cette socket : le moteur l'ouvre sans suivre de lien et
vérifie que c'en est une (`recettes/prise.rs`). L'écran d'une application et les
ports des services passent par la même porte.

Quand le réseau est en liste blanche, la page a les mêmes limites que la
recette : une CSP et un en-tête `Connection-Allowlist` n'autorisent qu'elle-même
et les domaines cochés. Le navigateur de `capturer_apercu` ne résout, lui aussi,
que ces domaines. `X-Frame-Options` et `frame-ancestors` de l'application sont
retirés, sinon la carte resterait vide. L'interface de Binome, elle, refuse
tout cadre (`frame-ancestors 'none'`, `X-Frame-Options: DENY`) : une application
montrée ne peut pas la recouvrir pour détourner un clic.

## 8. API

| Route | Rôle |
| --- | --- |
| `GET /api/projects/{id}/recettes` | recettes, erreur du fichier, proposition, applications des sous-dossiers, exécutions, adresses des aperçus |
| `POST …/recettes/proposer` | écrit la proposition, ou `montrer` pour `{ "dossier": "web" }` (409 si le fichier, ou `montrer`, existe déjà) |
| `PUT …/recettes/{nom}` | la commande donnée par l'humain : `{ commande, dossier, port }` |
| `POST …/recettes/{nom}/capture?taille=` | l'image de l'aperçu, en PNG |
| `POST …/recettes/{nom}/lancer` et `/arreter` | |
| `GET …/recettes/{nom}/journal?filtre=` | les 2000 dernières lignes, en texte |
| `GET …/apercus/{version}/image` | l'image d'une version montrée, en PNG |
| `GET …/apercus/{version}/journal?filtre=` | le journal de ses tests, tant que le moteur tourne |
| `POST …/apercus/{version}/tester` | lance ses tests ; 409 si une version plus récente existe |
| `POST …/apercus/tests/arreter` | arrête ceux qui tournent |

Le WebSocket envoie `{ "type": "montrees", "versions": […] }` à la connexion et
à chaque changement d'une version, et `{ "type": "recettes", "executions": […] }` à chaque
changement d'état, avec l'avis attendu (`avis`) et l'agent concerné
(`interlocuteur`). L'avis part par
`{ "type": "avis", "recette", "choix": "bon" | "changer" | "annuler", "texte", "images", "variante" }`.

## Limites

- La capture jointe à un avis montre la page d'accueil de l'application, pas
  l'endroit où l'humain a navigué : la page est d'une autre origine. Pour
  celui-ci, « Partager l'écran » (voir [captures.md](captures.md)).
- Une seule épreuve à la fois par projet : une nouvelle version arrête les tests
  de la précédente.
- Les tests ne voient pas `.git` : une commande qui en a besoin échoue.
- Binome tué net (`kill -9`, panne) n'arrête pas ses recettes : sans conteneur,
  elles restent en marche sur le PC.
- Un outil à rechargement à chaud (Vite…) montre lui-même ses erreurs par-dessus
  la page : Binome ne peut pas garder la version d'avant.
- L'adresse `*.localhost` est résolue par Chromium et Firefox ; Safari peut la
  refuser (non essayé).
- Dans la carte, un cookie `SameSite=Lax` posé par l'application n'est pas
  renvoyé (la page est dans un cadre d'un autre site) : pour une page de
  connexion, « Ouvrir » dans un onglet.
- Le stockage local d'un aperçu repart de zéro quand le moteur redémarre.
- Avec une liste noire de domaines, la page n'a pas de limite propre : une CSP ne
  sait pas l'exprimer. Le conteneur, lui, reste filtré.
- La surveillance suit 4000 dossiers au plus.
- Une application à fenêtre dans la carte n'a ni son ni processeur graphique, et
  le presse-papiers du PC n'y est pas relié.
- L'écran a été essayé avec un vrai TigerVNC, mais pas dans une image
  construite par un vrai moteur de conteneurs, ni sur un vrai bureau. Le clavier
  du téléphone n'est essayé qu'en simulation.

## Tests

`binome-core` (`recettes`), `binome-agents` (image, relais Node pour de vrai),
`cargo test -p binome-server --test chat recettes` (lancement, accords,
conteneur, relais HTTP et WebSocket, relance, capture avec un faux navigateur),
`cargo test -p binome-server --test chat epreuves` (copie figée, arrêt, échec
rendu à l'agent, accord sur le PC), `web/src/apercu.test.ts`,
`web/src/montrees.test.ts` et `web/e2e/apercu.spec.ts` (vrai Chromium des deux
côtés).
