# Accès depuis un autre appareil

Binome tourne sur le PC ; un téléphone, une tablette ou un autre ordinateur peut s'y connecter. C'est **fermé par défaut**, en HTTPS seulement, réservé aux appareils associés, et Binome ne s'expose jamais lui-même à Internet. La mise en page du téléphone est dans [telephone.md](telephone.md).

Tout se règle sur le PC, dans Réglages, rubrique « Appareils », « Accès depuis un téléphone ». Un appareil distant ne voit pas ces réglages et ne peut pas les changer.

## Ouvrir l'accès

| | Tailscale (conseillé) | Réseau local, avec un certificat |
| --- | --- | --- |
| Il faut | Tailscale sur le PC et l'appareil, même compte, HTTPS permis dans le réseau | le même réseau local |
| Marche dehors | oui, dans le réseau privé de l'humain | non |
| À installer sur l'appareil | l'application Tailscale | le certificat de Binome |
| Le moteur écoute sur | le PC seulement (`127.0.0.1`) | le PC, et l'adresse privée choisie |

**Tailscale.** S'il manque ou n'est pas connecté, la rubrique montre les étapes et « C'est fait, vérifier » ; « Ouvrir l'accès » attend. « Ouvrir l'accès » lance `tailscale serve --bg --https=<port> http://127.0.0.1:<port>` pour chaque port : l'interface, les cartes, et un par aperçu. « Fermer » les retire, sans toucher aux autres services publiés. Binome n'utilise jamais Funnel, qui ouvre à Internet. Les réglages s'appliquent un à la fois, dans l'ordre demandé : une ouverture lente ne défait pas une fermeture faite entre-temps. Une fermeture coupe les appareils aussitôt, même si Tailscale fait attendre la suite. Si Tailscale refuse, son message s'affiche avec les commandes ; sur certains systèmes, il faut d'abord `sudo tailscale set --operator=$USER`.

**Certificat.** Binome fait une autorité locale (`.certificat/` dans le dossier des projets, clé lisible par l'humain seul). Sur l'appareil, ouvrir une fois `https://<adresse>:<port>/certificat-binome.crt` malgré l'avertissement, puis l'installer. Elle ne peut signer que des adresses de réseau privé (10/8, 172.16/12, 192.168/16, 100.64/10) : la voler ne permet pas d'imiter un site. Le certificat du serveur est refait à chaque ouverture, pour 396 jours ; un moteur qui tourne plus longtemps sans redémarrer doit rouvrir l'accès. Si l'adresse du PC change, la choisir de nouveau.

## Associer un appareil

« Associer un appareil » montre un QR et un code de dix caractères, valable cinq minutes, une seule fois, et abandonné après dix essais faux. La rubrique dit quand l'appareil est associé, ou que le code est périmé. L'appareil l'échange contre **son** jeton (`POST /api/associer`), gardé dans son navigateur. Sur iOS, l'application installée n'a pas la mémoire de Safari : elle demande son propre code.

L'adresse d'un flux (déclencheur « appel depuis l'extérieur ») répond aussi par l'accès ouvert, sans appareil associé : son secret en tient lieu, et ne permet que de lancer ce flux.

Le moteur ne garde qu'une empreinte SHA-256 du jeton (`appareils.json`). « Retirer », confirmé par un second appui, ferme aussitôt les connexions de l'appareil ; fermer l'accès les ferme toutes. Une connexion s'abonne à ces coupures, puis revérifie l'appareil : une révocation faite pendant qu'elle s'ouvre l'arrête aussi. Tout ce que l'appareil connaissait s'éteint avec lui : voir « Cartes et aperçus ».

## Ce qu'un appareil peut faire

Travailler : projets, fil, cartes, voix, approbations, arrêt d'urgence, recettes. Par défaut il **ne peut pas** changer les réglages (application, projet), les secrets, les modèles de voix, restaurer ou effacer une sauvegarde, supprimer un projet, créer ou retirer l'adresse d'un flux ([flux.md](flux.md) § 4), ni parcourir les dossiers du PC. La case « Peut changer les réglages » le permet, appareil par appareil. Même alors, l'accès distant, le serveur MCP des agents et l'envoi de captures du système restent au PC.

## D'où vient une requête

`security::local_only` tranche (`crates/binome-server/src/acces/`) :

- **PC** : `Host` local, `Origin` locale ou absente, et ni relais (`X-Forwarded-For`) ni écouteur du réseau. Le jeton du moteur, et lui seul.
- **Appareil** : `Host` égal au nom réglé et à son port, `Origin` en HTTPS identique ou absente. Un jeton d'appareil, et lui seul.
- Le reste reçoit 403.

## Cartes et aperçus

Les cartes gardent leur origine à part : même nom, port suivant. Sur le PC, chaque aperçu d'application a son nom (`apercu-….localhost`) ; de loin, il prend un **port** (3 réservés par défaut, 0 à 8), le moins récemment demandé cédant le sien. Le port seul ne montre rien : l'adresse donnée par Binome porte un billet, échangé contre un cookie de session. Deux appareils qui regardent le même aperçu partagent son port. L'application se croit sur `localhost`, ce que les outils de développement attendent. Seule une recette déjà lancée a une adresse de loin.

Les billets des cartes (`/c/…`), de leurs fichiers (`/f/…`) et des aperçus appartiennent à **un** lecteur : cet appareil, ou le PC. Le moteur vérifie à chaque requête que le lecteur est encore associé, l'accès ouvert, et que la requête vient du bon côté. Révoquer un appareil éteint donc ses adresses et ses cookies, et coupe ce qui dure (WebSocket d'un aperçu, réponse sans fin, gros fichier en route), sans rien changer pour les autres appareils ni pour le PC. Après une fermeture puis une réouverture, un appareil encore associé retrouve les siennes. Une page déjà affichée reste à l'écran de l'appareil : la révocation ne l'efface pas.

## Limites

- Essayé avec un faux `tailscale` et un relais HTTPS, dans un Chromium qui simule un téléphone ; **ni avec un vrai Tailscale, ni sur un vrai téléphone**, ni avec le certificat installé sur Android ou iOS.
- Les cookies ne distinguent pas les ports : deux applications vues de loin partagent les leurs. Ceux de Binome ne leur sont jamais transmis, et le stockage du navigateur est vidé quand un port change d'application.
- Le mode certificat ne prend que des adresses IPv4.
