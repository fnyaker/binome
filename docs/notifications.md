# Notifications et résumé au retour

Ce qui attend l'humain, ce qui a échoué et ce qui a changé, calculé par Binome à partir de ce qu'il garde déjà (`crates/binome-server/src/resume/`). Aucun modèle n'est appelé.

## 1. Le centre de notifications

La cloche est en haut du panneau du projet, dans l'en-tête du téléphone et sur l'accueil ; la palette l'ouvre aussi (« Notifications »). Son nombre compte ce qui n'a pas encore été vu **sur cet appareil**. Ouvrir la fenêtre marque tout comme vu ; une chose qui attend encore reste dans la liste.

Elle range, par projet :

- **T'attend** : une autorisation, un avis sur une version montrée, des tests disparus à accepter, une question ou une relecture d'un flux, le réseau d'une carte, un compte à reconnecter, un agent en pause faute de budget ou d'abonnement ;
- **A échoué**, depuis 24 heures : un agent arrêté sur une erreur, un flux, les tests d'une version montrée, une carte en erreur.

Binome lui-même y a sa ligne quand une version plus récente existe, de lui ou d'un harness (`docs/entretien.md` § 2) ; elle mène au réglage.

Toucher une ligne y mène, dans un autre projet aussi. Seuls les projets ouverts depuis le démarrage du moteur y sont : dans les autres, rien ne tourne. L'interface relit le centre toutes les 20 secondes, et tout de suite quand le projet ouvert change.

Les notifications **du système** (`docs/telephone.md`) préviennent pour le projet ouvert, et pour les autres dès qu'une chose nouvelle y attend ou y échoue. Elles sont éteintes par défaut. Un appareil peut aussi être prévenu Binome fermé ([sonner.md](sonner.md)).

## 2. Le résumé d'un projet

Second onglet de la fenêtre. Pour la période choisie (depuis ma dernière absence, 24 heures, 7 jours, 30 jours, depuis le début) :

- ce qui attend maintenant, avec le travail des agents à reprendre de leur copie ;
- ce qui a échoué ;
- ce qui a changé : réponses des agents, code (fichiers, lignes), canevas, flux ; pas les gestes de l'humain qui regarde ;
- les statistiques : messages, réponses, temps de travail, jetons, coût, fichiers, flux, et le détail par agent. Un coût que le harness ne dit pas est « inconnu ».

Les essais d'un flux ne comptent pas. Un message compte au moment où il finit, pas où il commence.

## 3. Au retour

Au premier geste dans un projet après une absence, une phrase dit ce qui s'est passé : « Pendant ton absence : 2 nouveautés, 1 chose t'attend. » On ouvre le résumé ou on l'écarte. Rien ne s'affiche s'il ne s'est rien passé. L'absence compte à partir du dernier geste (souris, clavier, doigt) fait dans ce projet sur cet appareil.

Réglages, « Appareils », « Résumé à mon retour » : après 10 minutes, 30 minutes (par défaut), 2 heures, 8 heures, ou jamais.

## 4. Ce que les textes disent

Le nom d'un agent, d'un flux, d'une carte ; jamais un message, une commande, le titre d'une demande, un fichier ni du code. Les secrets du coffre sont masqués s'ils se glissent dans un nom, puis les noms sont coupés à 80 caractères.

## 5. Les routes

- `GET /api/notifications` : `[{ id, nom, attentes, echecs }]`.
- `GET /api/projects/{id}/resume?depuis=&moi=&nom=` : `{ projet, depuis, attentes, echecs, changements, stats }`. `depuis` est une date RFC 3339 ; absente : depuis le début. `moi` et `nom` : l'id et le nom de qui demande.

Une ligne vaut `{ cle, texte, quand?, ou?: { t, id } }`. `cle` reste la même pour la même chose.

Limites : le code relit au plus les 200 dernières versions, les flux les 500 dernières exécutions encore gardées. Les erreurs des cartes s'oublient quand le moteur redémarre.
