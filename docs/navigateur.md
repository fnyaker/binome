# Le navigateur des agents

Un agent peut ouvrir un vrai navigateur, pour essayer ce qu'il construit ou se
servir d'un site. L'humain le voit en direct dans une carte du canevas, et peut
prendre la main quand il le veut.

## 1. Pour l'humain

- La carte **Navigateur** se pose seule sur le canevas principal à la première
  page qu'un agent ouvre. Elle est aussi dans la bibliothèque (« + Modèle »).
- Un site nouveau se demande par une carte dans le fil : « Ouvrir exemple.fr
  dans le navigateur ». L'accord vaut tant que ce navigateur est ouvert, ou
  pour toujours si l'approbation « accès réseau nouveau » est sur « demander la
  première fois ».
- **Prendre la main** : la souris et le clavier vont à la page, et l'agent
  attend. C'est la bonne façon de se connecter à un site : l'agent ne voit pas
  le mot de passe. Maj+Échap rend le clavier à Binome. **Rendre la main** :
  l'agent, s'il attendait, reçoit un message et continue.
- Donner soi-même une adresse vaut accord pour ce site et donne la main.
- Ce qu'une page n'a pas pu charger est listé, avec « Autoriser et recharger ».
- **Fermer** oublie tout : cookies, connexions, historique.

## 2. Pour l'agent

| Outil | Rôle |
| --- | --- |
| `ouvrir_page` | une `adresse`, ou la `recette` d'une application du projet (son aperçu, voir [apercu.md](apercu.md)) |
| `lire_page` | la page en texte : titres, textes, champs, boutons, avec une référence (`[1e42]`) pour agir ; la console, les dialogues, les domaines bloqués |
| `agir_page` | cliquer, écrire, choisir, appuyer sur une touche, défiler, reculer, changer d'onglet ou de taille d'écran |
| `voir_page` | une image de la page |
| `fermer_navigateur` | ferme et oublie |

La lecture vient de l'arbre d'accessibilité de la page, 300 lignes à la fois :
c'est court, et ce qui n'est pas accessible s'y remarque. Une référence ne vaut
que pour la page où elle a été lue. Un geste rend la page telle qu'elle est
après, une fois chargée. Une question de la page (`confirm`, `prompt`) est
refusée, sauf si le geste porte `accepter`.

## 3. Le réglage

« Navigateur des agents » (`browser`), dans l'application, le projet ou l'agent :

| Valeur | Effet |
| --- | --- |
| `rules` (par défaut) | les règles du réseau ([securite.md](securite.md) § 6) ; un site qui n'est dans aucune liste se demande |
| `open` | tout Internet sans demander, sauf les domaines bloqués, le PC et le réseau local, qui se demandent toujours |
| `off` | pas de navigateur ; un navigateur ouvert se ferme |

## 4. Sécurité

- **Un navigateur à part.** Sans fenêtre, avec un profil neuf, effacé à la
  fermeture : celui de la machine avec son propre bac à sable, ou celui de Binome
  dans son conteneur (§ 6). Il ne
  voit ni le profil de l'humain, ni ses mots de passe, ni ses extensions. Un par
  agent : ils ne partagent rien.
- **Aucun port de pilotage.** Binome lui parle par un tube : aucun autre
  programme du PC ne peut s'y brancher.
- **Tout le réseau passe par Binome.** Un proxy propre à chaque navigateur
  applique les règles à chaque requête, celles des images et des scripts
  comprises, et les note au journal d'audit. Le navigateur ne résout aucun nom
  lui-même, et WebRTC ne contourne pas le proxy.
- **Le PC et le réseau local** se demandent toujours, port par port pour le PC
  (`localhost:5173`), sauf si le réseau de l'agent est illimité. Un nom public
  qui mène à une adresse privée est refusé. Le moteur de Binome et l'origine des
  cartes ne sont jamais joignables ; les aperçus des recettes le sont.
- **Ce qu'écrit une page est une donnée.** Tout ce qu'elle rend à l'agent (texte,
  titre, onglets, console, dialogues) est dans un cadre qui le dit, et qu'elle ne
  peut pas refermer ; ses consignes lui demandent de ne pas obéir à une page, et de
  demander avant de payer, publier, envoyer ou supprimer. Cela réduit le risque
  d'une page piégée sans l'annuler : le garde-fou sûr reste la liste des sites
  permis. Ne laisse pas un agent sans surveillance sur un compte important.
- **Agir sur un site** (cliquer, écrire) laisse passer la demande d'accord du
  harness, s'il en fait une : ce qu'un formulaire envoie ne s'annule pas. Sur
  une page du PC, l'application qu'on essaie, Binome accepte seul.
- **Ce qui n'existe pas exprès** : exécuter du JavaScript choisi par l'agent,
  ouvrir un fichier du PC, envoyer ou télécharger un fichier. Les demandes de
  caméra, de micro ou de position sont refusées.
- L'arrêt d'urgence, l'archivage et le retrait de l'agent ferment le navigateur.
  Les secrets du coffre sont masqués dans les textes rendus.

## 5. Limites

- 4 navigateurs ouverts par projet, 10 onglets chacun ; fermeture après
  15 minutes sans geste ni regard.
- Un cadre d'un autre site n'est pas lu en texte : l'agent le voit avec
  `voir_page` et clique par coordonnées.
- Certains sites refusent un navigateur sans fenêtre ; Binome ne le cache pas.
- Il faut, sur la machine de Binome, Podman ou Docker, ou un navigateur de la
  famille Chromium. Un navigateur qu'un agent installe dans son conteneur ne sert
  pas à ces outils.
- La première fois, le navigateur de Binome se télécharge : quelques minutes.
- Le mot de passe que tape l'humain reste invisible, mais l'agent agit ensuite
  dans la session ouverte.

## 6. Où il tourne

Un Chromium, Chrome, Brave ou Edge installé sur la machine de Binome sert
d'abord. Sans lui (un serveur, Docker Compose, un PC avec Firefox), Binome lance
le sien dans un conteneur, même quand les agents travaillent sur le PC. Cela vaut
pour `ouvrir_page`, `essayer_carte` et `capturer_apercu`.

- **L'image** (`binome-navigateur`, environ 460 Mo à télécharger) se construit au
  premier appel. S'il faut plus de 45 secondes, l'agent reprend la main et reçoit
  un message quand elle est prête. Elle se refait seule après un mois, l'ancienne
  servant en attendant : un vieux navigateur a des failles connues.
- **Un conteneur par navigateur**, retiré à la fermeture : aucun réseau, aucun
  droit, rien où écrire hors de `/tmp`, rien du projet. Il ne voit que les
  sockets de Binome : le proxy qui filtre et, pour un essai de carte ou une
  capture, les ports de Binome utiles à la page.
- Chromium y tourne sans son bac à sable, qui demande des droits que le conteneur
  n'a pas : le conteneur en tient lieu. Une page qui prendrait Chromium en défaut
  aurait ce navigateur jetable et les sites ouverts dedans, pas la machine.
- Ses limites de mémoire et de processeur sont celles des conteneurs du projet. Il
  ne compte pas dans les places de la machine : l'agent qui l'attend en tient déjà
  une.

## 7. Fonctionnement

`crates/binome-server/src/navigateur/` : `cdp.rs` (le protocole de Chromium par
tube), `session.rs` (un navigateur, ses onglets, ses gestes), `page.rs` (la page
en texte, les touches, les adresses), `outils.rs` (MCP), `vue.rs` (la carte),
`lieu.rs` (la machine ou le conteneur, dont l'image et la commande sont dans
`crates/binome-agents/src/navigateur.rs`).
La politique du réseau est dans `chat/navigateur.rs`, le proxy dans `reseau.rs`.

`GET /ws/navigateur/{projet}` : le moteur envoie l'état en JSON
(`{ "type": "etat", "ouverts", "vu" }`) et les images de la page en JPEG ;
l'interface envoie `voir`, `main`, `aller`, `souris`, `touche`, `texte`…
L'image n'est prise que si une carte regarde.

## Tests

`cargo test -p binome-server navigateur` (vrai proxy et vrai protocole, avec un
faux Chromium en Node), `web/src/navigateur.test.ts` et
`web/e2e/navigateur-agents.spec.ts` (un vrai Chromium piloté par l'agent puis
par l'humain).
