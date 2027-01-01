# Flux de travail (chantiers 9, 10 et 11)

Un **flux** est une suite d'étapes reliées : un agent écrit, un autre critique,
un script teste, une condition choisit la suite, l'humain valide. On le dessine
sur le canevas, on le lance d'un bouton ou il part tout seul, et on le suit en
direct. Les agents peuvent en écrire et en lancer ; un flux écrit par un agent
attend la validation de l'humain avant de s'exécuter.

## 1. Modèle

Les flux sont dans le document du projet (`flux`, `crates/binome-flux/src/doc.rs`),
donc édités à plusieurs et annulables comme le reste. Une copie lisible est
écrite dans `flux/<nom>.json`, dans le dossier du projet chez Binome ; un lien y
nomme les étapes par leur nom.

| Étape (`sorte`) | Ce qu'elle fait | Sorties |
| --- | --- | --- |
| `depart` | ce que le flux demande (`champs`) et ce qui le lance (`declencheurs`) | `sortie` |
| `agent` | un agent du projet, ou un agent jetable (`neuf`), reçoit une consigne ; avec `copie`, il est jetable et travaille dans sa propre copie des fichiers ([copies.md](copies.md)) ; avec `role`, une copie de l'agent tient ce rôle ([roles.md](roles.md)) | `sortie`, `erreur` |
| `modele` | un modèle seul, sans outil ni mémoire | `sortie`, `erreur` |
| `script` | du shell, du Python ou du JavaScript, dans les mêmes conteneurs que les recettes ; du Rust, que Binome compile ([rust.md](rust.md) § 5) ; ou des recettes du projet | `sortie`, `erreur` |
| `afficher` | écrit dans une note ou dans l'état d'une carte ; sans élément choisi, pose une note et la reprend ensuite, ou, avec `modele`, une carte neuve de ce modèle, dont l'état reçoit aussi `execution` | `sortie`, `erreur` |
| `lire` | un élément, un document ou un fichier texte (1 Mio au plus) | `sortie`, `erreur` |
| `publier` | un événement sur le bus des cartes ([cartes.md](cartes.md) § 12) | `sortie`, `erreur` |
| `saisie` | attend que l'humain remplisse un formulaire | `sortie`, `erreur` |
| `validation` | attend que l'humain accepte ou refuse | `accepte`, `refuse`, `erreur` |
| `condition` | des tests (valeur, comparaison, attendu) | `oui`, `non` |
| `reunir` | attend plusieurs branches et réunit ce qu'elles donnent | `sortie` |
| `boucle` | répète pour chaque valeur d'une liste, ou jusqu'à ce que des tests passent (10 tours sauf avis contraire, 1000 au plus) | `encore`, `fini` |
| `sous_flux` | lance un autre flux et attend son résultat | `sortie`, `erreur` |
| `resultat` | ce que le flux rend ; peut être un refus | aucune |

**Valeurs.** Un texte cite une valeur entre doubles accolades :
`{{ entree.sujet }}` (ce que le flux a reçu), `{{ precedent }}` (l'étape
d'avant), `{{ relecture.sortie.verdict }}` (ce que donne l'étape « Relecture »,
champ `verdict`), `{{ relecture.erreur }}` (pourquoi elle a échoué). Une valeur insérée n'est jamais relue comme un gabarit. Un script reçoit son `entree`
sur son entrée standard, en JSON ; sans `entree`, il reçoit toutes les valeurs du
flux. N'écris pas une valeur dans le code du script : elle deviendrait du code.

**Recettes.** Un script dont le `langage` est `recette` lance celles du projet
([apercu.md](apercu.md)), une par ligne dans `code`, comme si l'humain les lançait :
elles se voient dans la carte Aperçu. L'étape finit quand la dernière a réussi, ou
que son serveur répond (il reste ouvert) ; elle échoue à la première qui échoue,
avec le résumé de son journal. `tester?` passe une recette que le projet n'a pas.
Sans fichier de recettes, celles que Binome propose sont d'abord écrites.
`deployer` ne part pas d'un flux.

**Images et services.** Avec le `langage` `image`, un script fabrique les images des
services du projet sans rien lancer ; avec `services`, il les lance, attend qu'ils
répondent et rend `{ recette, adresse, services }`. `code` nomme la recette, vide : la
première. L'humain accepte ce que le fichier Compose lancera, une fois par exécution
([services.md](services.md)) ; ce temps d'attente compte dans le `delai` de l'étape.

**Avis sur l'application.** Une `validation` avec `apercu` (le nom d'une recette, `montrer`
d'habitude) pose la carte Aperçu si elle manque, et « Voir l'aperçu » y mène.

**Champs.** `texte`, `texte_long`, `nombre`, `case`, `choix`, `liste`, `json`.
Sur une étape agent ou modèle, ils imposent une réponse structurée ; une réponse
mal écrite est redemandée une fois.

**Ordre.** Une étape part quand toutes ses branches d'arrivée sont décidées et
qu'une au moins est prise. Les branches sans rapport avancent en même temps. Une
étape qui échoue suit sa sortie « En cas d'échec » si elle est reliée ; sinon le
flux échoue. `essais` (10 au plus) et `delai` se règlent sur l'étape.

## 2. La carte Flux

Le bouton « Flux » de la barre du canevas pose la carte (modèle `flux`, clé
`editeurFlux` du manifeste), ou montre celle qui est déjà là. Elle liste les flux
du projet, ce qui tourne (avec « Arrêter »), les dernières exécutions, et de quoi
commencer : un flux vide, ou un modèle : du projet, commun à tous, livré.

Modèles livrés : écrire puis critiquer, avis croisés, tester puis corriger,
relire les réponses d'un agent, recherche approfondie ([recherche.md](recherche.md)), relire avant l'envoi de code, un autre regard (un
agent testeur, voir [qualite.md](qualite.md) § 5), point du matin, départager (le
juge d'un tournoi, [tournoi.md](tournoi.md)), juges avant de finir
(trois juges à la fin d'un tour, un refus remet l'agent au travail), vérifier après
un commit (`verifier` et `tester` ; si ça casse, un agent explique dans une note),
compiler puis montrer (`construire` et `montrer`, avec un agent qui corrige : Rust,
Node, Python et tout ce que les recettes savent faire), déployer puis demander l'avis
(images, services, avis ; un refus revient à l'agent, quatre tours au plus), débat, pré-mortem, rétrospective et
quiz après un commit ([apprentissage.md](apprentissage.md)).

« Garder comme modèle du projet » et « … pour tous » (menu du flux) le rangent dans
la bibliothèque des modèles ([modeles.md](modeles.md) § 1) ; le même nom en fait une
nouvelle version. Un modèle est une copie : la suite ne le change pas. Pour tous
les projets, il perd ce qui n'existe que dans le sien : les éléments du canevas
choisis dans ses étapes, et les déclencheurs « changement d'un élément ». Copié, un
flux dont un agent n'est pas dans le projet le confie au premier. Un flux
d'agent pas encore validé ne devient pas un modèle. Un modèle de projet peut en
proposer un à cocher ([modeles-de-projet.md](modeles-de-projet.md)).

**Les agents changent.** Une étape nomme son agent. Renommé dans les réglages du
projet, il est suivi partout : étapes et « fin de tour de … ». Une étape sans aucun
agent reçoit le premier du projet dès qu'il y en a un. Un agent retiré laisse ses
étapes : Binome le dit dans le fil, la liste marque le flux « Étapes sans agent », et
l'éditeur propose à qui les confier, d'un clic.

## 3. L'éditeur

- Un lien se tire d'un port à une étape ; lâché dans le vide, il propose l'étape
  à ajouter. Le « + » d'un port fait de même d'un clic.
- Tout se fait aussi sans la souris : le panneau de l'étape relie chaque sortie
  par une liste, et règle le reste.
- Molette, touchpad et doigts font comme sur le canevas : deux doigts déplacent le
  dessin, pincer ou un cran de souris zoome.
- Un problème se lit sur l'étape et sous le réglage en cause. « Prêt » veut dire
  que rien n'empêche le flux de partir.
- « Essayer » exécute une seule étape, avec des valeurs d'exemple. L'étape agit
  pour de vrai : un script s'exécute, une note s'écrit.
- « Ranger » (menu) replace les étapes. Annuler et rétablir sont ceux du canevas.
- Quand un agent modifie le flux, le dessin change sous les yeux de l'humain.

## 4. Déclencheurs

Ils se choisissent sur l'étape de départ. Chacun apporte ses valeurs dans
`entree`.

| Genre | Quand | Valeurs apportées |
| --- | --- | --- |
| bouton | « Lancer », toujours possible | — |
| `commande` | `/nom` dans le fil | `agent` |
| `outil` | un agent appelle `flux_<nom>` ou `lancer_flux` | `agent` |
| `fin_de_tour` | un agent finit de répondre ; un refus le remet au travail, `renvois` fois au plus (2) | `agent`, `demande`, `reponse` |
| `avant_push` | du code va partir vers un dépôt distant | `agent`, `depot`, `distant`, `branche`, `commits`, `fichiers`, `diff` |
| `version_montree` | un agent montre une version de l'application (voir [apercu.md](apercu.md) § 6) ; un rejet ou une version plus récente arrête le flux, un refus revient à l'agent | `agent`, `version`, `recette`, `question`, `demande` (tes derniers messages du fil, avis compris) |
| `apres_commit` | un commit vient d'être fait dans le dépôt du projet | `agent`, `auteur`, `commit`, `titre`, `message`, `branche`, `fichiers`, `diff` |
| `appel_exterieur` | un autre logiciel appelle l'adresse secrète du flux | `corps` (tout ce qu'il a envoyé), et les champs du départ pris dedans |
| `minuteur` | toutes les n minutes, ou à une heure, certains jours | `date` |
| `evenement` | un sujet du bus des cartes | `sujet`, `donnees`, `auteur` |
| `element` | un élément du canevas change | `element`, `titre`, `texte` |
| `fichier` | un fichier du dossier de travail change (un motif) | `fichiers` |

Un flux « hors service » ne part plus tout seul ; on peut encore le lancer. Après
un arrêt d'urgence, ou dans un projet archivé, rien ne part seul.

**Avant l'envoi de code** : un flux qui refuse, qui échoue ou qui attend sa
validation bloque l'envoi, car on ne sait pas. Il part quand l'humain ou un agent
pousse depuis Binome (voir [code.md](code.md) § 4), avant l'accord de l'humain.

**Après un commit** : le flux part pour chaque commit fait dans Binome, par
l'humain (carte « Code ») ou par un agent (outil `commiter`). Un commit fait
ailleurs, dans un terminal ou par un agent avec `git`, est vu aussi : Binome lit
le journal que Git tient dans `.git/logs/HEAD`, sans lancer Git ni suivre de lien.
Limites : d'une rafale de commits faits ailleurs, seul le dernier compte ; tirer,
fusionner, rebaser et changer de branche ne sont pas des commits ; ceux faits
pendant que Binome est fermé, dans une copie de travail d'agent, ou dans un
dossier dont `.git` est un simple fichier, ne lancent rien ; ceux faits pendant
que le flux travaille, ou dans les 4 secondes qui suivent, sont tenus pour les
siens. Les différences sont coupées à 60 000 caractères.

**Appel depuis l'extérieur** : le flux n'a pas d'adresse tant que l'humain ne la
crée pas (étape de départ, « Créer l'adresse »). Elle contient un secret de 64
signes, montré une seule fois. Un autre logiciel l'appelle ainsi :

```sh
curl -X POST -d '{"titre": "Panne"}' http://127.0.0.1:<port>/api/appels/<projet>/<flux>/<secret>
```

La réponse est `202 { "execution" }` : le flux est parti, on n'attend pas sa fin.
Sinon : 404 (adresse inconnue, ou retirée), 400 (corps qui n'est pas du JSON, champ
manquant), 413 (plus de 256 Kio), 409 (flux hors service, à valider, projet
archivé ou arrêté), 429 (plus de 20 départs en une minute). Rien de nouveau ne
s'ouvre au réseau : l'adresse répond là où le moteur écoute déjà, sur le PC, et
par l'accès distant s'il est ouvert ([acces-distant.md](acces-distant.md)). Un
service d'Internet qui ne passe pas par là ne peut donc pas l'appeler.
« Changer d'adresse » et « Retirer l'adresse » coupent l'ancienne aussitôt. Binome
n'en garde que l'empreinte, dans `.appels/`, hors du projet : ni une copie du
flux, ni une sauvegarde ne l'emportent.

**Rondes** : ce qu'un flux vient d'écrire ne le relance pas, et au-delà de 20
départs automatiques en une minute, le flux s'arrête de partir et le fil le dit.

## 5. Questions à l'humain

Une étape « Saisie » ou « Validation » s'affiche dans le suivi du flux, au-dessus
du champ de message de la conversation et, si l'étape le demande (`carte`), dans
une carte du canevas (clé `demandeFlux`). Une notification système la signale
quand elles sont allumées. La première réponse gagne, et la carte disparaît. Le
temps passé à attendre l'humain ne compte pas dans la durée du flux, et ne prend
pas de place.

## 6. Exécutions

Le suivi montre le flux tel qu'il était au lancement, l'étape qui travaille, la
réponse de l'agent en direct, puis ce que chaque étape a reçu et donné. États :
attend sa place, en cours, réussie, refusée, échouée, arrêtée, interrompue
(Binome s'est fermé pendant qu'elle tournait ; « Rejouer » la reprend).

L'historique est dans le `journal.sqlite` du projet. Une valeur y est coupée à
64 Kio et les secrets y sont masqués. Pour une étape répétée, les 30 derniers
passages sont gardés.

**Rejouer** relance une exécution finie avec la même entrée, sur le flux tel qu'il
est maintenant : du début, ou d'une étape choisie (« Repartir d'ici »), ce qu'ont
donné les étapes d'avant étant gardé. Une étape répétée se rejoue depuis sa boucle.

Une étape qui agit (agent, script, autre flux, écriture sur le canevas,
événement) ne se refait que si l'humain coche « Refaire aussi ». Sinon :

- elle devait agir sur la même chose : elle rend ce qu'elle avait donné, marquée
  « Repris tel quel » ;
- elle agirait sur autre chose, ou avait échoué : elle s'arrête, « Prête », et
  attend « Avancer » ;
- elle n'avait jamais été jouée, ou c'est d'elle qu'on repart : elle part.

Une valeur coupée ou qui contenait un secret n'est jamais resservie : une étape
qui en dépend oblige à repartir de plus haut. L'entrée d'un flux est gardée
jusqu'à 1 Mio pour cela.

**Pas à pas** : le flux attend avant chaque étape et montre ce qui vient d'être
donné et ce qu'elle va recevoir. « Avancer » la fait partir, « Dérouler le reste »
ne s'arrête plus. Se choisit au lancement comme au rejeu ; l'attente ne compte pas
dans la durée du flux et n'occupe pas de place.

Réglages (application, rubrique « Flux ») :

| Réglage | Défaut | Bornes |
| --- | --- | --- |
| Flux en même temps, par projet (`flowLimit`) | 3 | 1 à 20 |
| Durée d'une étape, en minutes (`flowStepMinutes`) | 10 | 1 à 1440 |
| Durée d'un flux, en minutes (`flowMinutes`) | 60 | 1 à 1440 |
| Flux lancés l'un par l'autre (`flowDepth`) | 3 | 1 à 10 |
| Exécutions gardées par flux (`flowHistory`) | 50 | 1 à 1000 |
| Versions gardées par flux (`flowVersions`) | 30 | 1 à 500 |

Le projet peut remplacer chacun d'eux.

## 7. Versions

Chaque modification d'un flux est gardée : qui, quand, ce qui a changé (menu du
flux, « Versions »). Les gestes d'un même humain en moins de cinq minutes font une
seule version ; chaque écriture d'un agent en fait une. Déplacer une étape à
l'écran n'en fait pas. Ouvrir une version montre le flux d'alors et, réglage par
réglage, ce qui a changé depuis. « Revenir à cette version » fait une version de
plus : rien n'est perdu. Une version d'un agent que l'humain n'a jamais validée
attend toujours sa validation. Si le nom d'alors est pris, le flux garde le sien.

Elles sont dans le `journal.sqlite` du projet ; seules les dernières restent
(`flowVersions`). Un flux modifié avant l'arrivée des versions garde son état
d'avant au premier changement. Les outils des agents ne les lisent pas.

## 8. Depuis une carte

`binome.flux.lancer(nom, entree?)` lance un flux et rend une promesse de son
résultat ; un échec, un refus ou un arrêt la rejette, avec la raison. Le manifeste
nomme les flux permis : `"flux": ["relecture"]`. Une carte ne lance rien d'autre. Une
carte livrée et restée telle quelle lance le flux livré de ce nom si le projet n'en a pas.

## 9. API et outils des agents

Tout est sous `/api/projects/{id}`. Dessiner un flux passe par le document
partagé, pas par l'API.

| Route | Rôle |
| --- | --- |
| `POST /flux/verifier` | les problèmes d'un flux, et ses étapes rangées |
| `POST /flux/{flux}/lancer` `{ entree, pas? }` | lance ; rend `{ execution }` |
| `POST /flux/{flux}/valider` | l'humain valide le flux d'un agent |
| `GET`, `POST`, `DELETE /flux/{flux}/adresse` | l'adresse de l'extérieur : son état, une neuve (son secret n'est rendu qu'ici), la retirer |
| `GET /flux/{flux}/versions`, `GET /flux/{flux}/versions/{n}` | les versions ; une version, et ce qui a changé depuis |
| `POST /flux/{flux}/versions/{n}/retour` | l'humain y revient |
| `POST /flux/{flux}/etapes/{etape}/essayer` | essaie une étape |
| `GET /flux/executions?flux=&limite=` | les dernières exécutions, sans leurs valeurs |
| `GET /flux/executions/{e}` | une exécution entière |
| `POST /flux/executions/{e}/arreter`, `repondre` | arrêter, répondre à une étape `{ etape, valeur }` |
| `POST /flux/executions/{e}/relancer` `{ depuis?, effets?, pas? }` | rejoue ; rend `{ execution }` |
| `POST /flux/executions/{e}/avancer` `{ etape?, tout? }` | fait partir une étape prête, ou toutes |
| `POST /flux/avant-push?agent=` | les flux « avant l'envoi » jugent un envoi |
| `POST /cartes/{carte}/flux` `{ nom, entree }` | `binome.flux.lancer` |
| `GET /flux/modeles` | les modèles : `[{ niveau, id, version, flux }]` |
| `POST /flux/modeles` `{ flux, niveau }` | garde un flux comme modèle (`projet` ou `commun`) ; rend `{ id, version }` |
| `DELETE /modeles/{niveau}/{id}` | l'oublie |

`POST /api/appels/{projet}/{flux}/{secret}` est la seule route sans jeton : elle
lance ce flux, et rien d'autre.

Outils MCP : `lister_flux`, `lire_flux`, `lancer_flux`, `etat_execution`,
`arreter_execution`, `creer_flux`, `modifier_flux`, et un outil `flux_<nom>` pour
chaque flux au déclencheur « outil ». `lancer_flux` rend le résultat ; au-delà de
90 secondes, il rend le numéro de l'exécution et l'agent est prévenu de la fin.

## 10. Sécurité

- Un flux créé ou modifié par un agent attend l'humain (approbation `flow`, voir
  [securite.md](securite.md) § 2). La carte Flux et le fil proposent de le relire.
- Un script suit les conteneurs, le réseau et les secrets du projet, comme une
  recette. Un script arrêté s'arrête avec tout ce qu'il a lancé.
- L'adresse d'un appel de l'extérieur : secret au hasard, comparé à temps constant
  par son empreinte, absent du document, du fil, de l'historique et des journaux ;
  même réponse pour un projet, un flux ou un secret inconnu. Un appareil distant
  ne la crée, ne la change et ne la retire que s'il a le droit de changer les
  réglages. Un agent ne la voit jamais. Ce que l'appel envoie est une donnée : un
  agent qui la lit peut être trompé, garde ses permissions serrées.
- L'arrêt d'urgence, l'archivage et la fermeture arrêtent toutes les exécutions.

## Tests

| Niveau | Ce qui est vérifié |
| --- | --- |
| Unitaires (`binome-flux`) | lecture et écriture, vérification, gabarits, conditions, ordre des étapes, minuteurs, disposition, modèles livrés |
| Intégration (`tests/chat/flux.rs`) | chaque sorte d'étape contre le faux harness, branches, boucles, échecs, arrêt, rejeu, pas à pas, interruption, déclencheurs, appels de l'extérieur, versions, validation, avant l'envoi, flux livrés, bibliothèque, outils et API |
| Front (`src/flux`) | modèle, écriture dans le document, tracé, récits, lancement |
| Navigateur (`e2e/flux.spec.ts`) | dessiner à la souris, lancer, suivre, arrêter ; tout faire sans la souris ; relire le flux d'un agent et répondre à ses questions ; lancer depuis une carte ; téléphone ; ce qui suit un lancement (`e2e/flux-suite.spec.ts`) : pas à pas, rejeu, versions, adresse, modèles |

## Ce qui reste

- Les scripts en Rust viennent avec le chantier 20.
