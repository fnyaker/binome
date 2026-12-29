# Le connecteur : relier une machine au serveur

Le serveur Binome garde tout ; une **machine** (le PC, un worker) exécute des conteneurs pour lui. Le **connecteur** est le petit programme qui tourne sur cette machine. Ce document dit comment relier un PC, puis décrit le transport, la crate `binome-connecteur` : s'inscrire, rester relié, ouvrir des flux, envoyer des fichiers.

**Une machine reliée ne reçoit du travail que si elle accepte des projets** (`--projets`). Elle prend alors rang dans les places ([machines.md](machines.md)), et un agent peut y travailler : [conteneurs-distants.md](conteneurs-distants.md). Sans ce choix, elle se voit seulement dans les Réglages.

## Relier un PC

1. Ouvrir l'accès à Binome ([acces-distant.md](acces-distant.md)) : le PC passe par la même adresse que le téléphone.
2. Dans Réglages, « Machines », « Ajouter un PC » donne une commande, bonne une fois et quinze minutes.
3. La coller sur le PC, où Binome est installé : `binome connecter 'https://…#…'`. Il est relié tant qu'elle tourne.

| Option | Effet |
| --- | --- |
| sans invitation | revient au serveur déjà connu, avec la clé gardée |
| `--nom` | le nom à montrer ; par défaut, celui du PC |
| `--coeurs`, `--memoire` (Mo) | ce que le PC offre au plus ; par défaut, tout. Gardé pour les fois suivantes, jamais plus que ce que le PC a |
| `--projets` | les projets dont ce PC lance les conteneurs : `tous`, `aucun` (par défaut), ou leurs identifiants. Gardé aussi |
| `--worker` | inscrit la machine comme worker et rend la main ; l'installation s'en sert ([workers.md](workers.md)) |
| `--eteindre` | rend le travail en cours, puis dit quand éteindre ce PC ([eteindre.md](eteindre.md)) ; `--forcer` : sans attendre ce qui bloque |

Le PC garde son inscription dans `~/Binome/connecteur/`. Une nouvelle invitation ne remplace l'ancienne inscription qu'une fois acceptée. La commande s'arrête d'elle-même, avec la raison, si le PC est retiré, refusé, ou remplacé par une autre commande.

**Qui gère les machines.** Le PC qui héberge Binome, et un appareil associé marqué « À moi » : un PC relié reçoit les fichiers des projets. Les autres appareils ne voient même pas la liste, et un agent n'a aucun outil pour cela.

| Route | Rôle |
| --- | --- |
| `GET /api/machines` | l'adresse à joindre (`null` : accès fermé) et les machines inscrites |
| `POST /api/machines/code` `{ "worker": bool }` | l'invitation et la commande ; 409 si l'accès est fermé |
| `DELETE /api/machines/{id}` | retire la machine et la coupe |
| `POST`, `DELETE /api/machines/{id}/arret` | « J'éteins ce PC », et y renoncer : [eteindre.md](eteindre.md) |
| `/api/machines/lien` | la connexion d'une machine, sans jeton : elle prouve qui elle est à l'intérieur |

Fermer l'accès coupe les machines ; elles reviennent seules à la réouverture. Côté serveur, `machines.json` et `serveur.pem` sont dans le dossier des projets. Un `machines.json` abîmé est une erreur montrée, jamais une liste vide.

## Règles

- **La machine appelle, jamais l'inverse.** Rien n'est à ouvrir sur une box.
- **Le PC décide de ce que le serveur peut y faire.** Tout est refusé par défaut, et la vérification se fait sur le PC.
- **Une clé par machine**, faite sur elle. La clé privée n'en sort jamais.
- **Une fin voulue ne se confond jamais avec une coupure.**

## S'inscrire

1. Le serveur fait une **invitation**, `https://binome.exemple.net:443#…`. Après le `#` : l'empreinte du certificat du serveur (32 octets) et un code au hasard (16 octets), en base64. Un navigateur n'envoie jamais cette partie.
2. L'humain la copie sur le PC. Le connecteur fait sa clé, garde le tout dans un fichier en 0600, et appelle.
3. Le serveur vérifie le code, inscrit l'empreinte du certificat de la machine, et le code est usé.

La machine annonce aussi ses **moyens**, cœurs et mémoire offerts, à chaque connexion. Le serveur garde les derniers. Rien ne les prouve : c'est au PC de faire respecter ses limites.

Le nom proposé par la machine est ramené aux règles de `binome-machines` (minuscules, chiffres et tirets, 40 au plus ; « serveur » est réservé) et reçoit un numéro s'il est déjà pris.

Le code sert une fois et se périme après la durée choisie par l'appelant. Le serveur n'en garde que l'empreinte, en mémoire : le redémarrer annule les codes en attente. Si la réponse se perd en route, la machine revient avec sa clé, et le code resté dans son fichier ne gêne pas. Le registre (`machines.json`) ne contient que des empreintes : le lire ne permet pas de se faire passer pour une machine.

**Retirer une machine** coupe ses flux tout de suite et sa connexion en quelques secondes au plus. Sa clé ne sera plus jamais acceptée : pour revenir, elle s'inscrit de nouveau, avec une clé neuve.

## La connexion

| Couche | Choix |
| --- | --- |
| Chemin | WebSocket sur l'adresse ordinaire de Binome, `/api/machines/lien` |
| Chiffrement | TLS 1.3 de bout en bout, un certificat de chaque côté, échange de clés hybride X25519 et ML-KEM-768 |
| Flux | yamux |

Le chiffrement est **à l'intérieur** du WebSocket. Un relais HTTPS (Tailscale, un proxy) ne voit donc rien et ne peut rien changer. Le HTTPS du dehors, lui, n'est pas vérifié : un serveur au certificat fait maison doit marcher, et c'est l'empreinte de l'invitation qui reconnaît le serveur. Un imposteur à la même adresse est refusé avant que la machine ait dit quoi que ce soit.

Rien ne s'ouvre avant que le serveur ait reconnu la machine. Au plus 32 machines se présentent à la fois, dix secondes chacune ; les suivantes réessaient.

| Événement | Ce qui se passe |
| --- | --- |
| Rien à dire | un signe de vie de chaque bout toutes les 15 s |
| 45 s sans rien recevoir | le lien est déclaré perdu |
| Coupure | nouvel appel après 1 s, puis deux fois plus long à chaque échec, 60 s au plus, avec une part de hasard. Un lien qui a tenu 45 s remet le délai à 1 s |
| Le serveur redémarre | il le dit, et la machine rappelle |
| Code faux, machine inconnue ou retirée | le connecteur s'arrête : seul l'humain peut y remédier |
| Versions différentes, serveur trop occupé | il continue d'essayer |
| La même clé sur deux machines | la dernière arrivée reste, l'autre s'arrête |

`Connecteur::reessayer` évite d'attendre, par exemple au retour du réseau.

## Les flux

Chaque bout peut ouvrir un flux, avec un **genre** (« fichier », « conteneur »…) et des détails propres au genre. L'autre bout répond oui ou non avant le premier octet.

- **Permis.** Les genres acceptés, à quelles conditions, et le débit. Une condition porte sur un champ des détails : `{"conteneur": {"projet": ["…"]}}` n'accepte que les conteneurs de ce projet. Un champ absent est refusé. Le permis se change à chaud : les flux ouverts qui ne sont plus permis sont coupés. L'autre bout le reçoit, pour savoir quoi demander, et ne peut pas le changer.
- **Débit.** Par flux et dans chaque sens, en octets par seconde. Celui qui ouvre peut limiter le sien davantage.
- **Indépendance.** Un flux que personne ne lit se bloque seul. Au plus 200 flux ouverts par chaque bout ; ensuite, ouvrir attend. L'autre bout ne fait pas occuper plus de 256 Mio.
- **Lien perdu.** Un flux qui attend l'apprend tout de suite, par une erreur ; ce qui était déjà arrivé reste à lire.
- **Fin.** Fermer l'écriture (`shutdown`) dit que tout est envoyé. Lâcher un flux sans le faire donne une erreur à la lecture, comme une panne de réseau.

## Les fichiers

Un fichier est reconnu par son empreinte SHA-256. Celui qui reçoit l'écrit dans un dossier à lui, sous cette empreinte : **le nom annoncé n'est qu'une étiquette** et ne désigne jamais un endroit du disque. Celui qui appelle déplace ensuite le fichier où il faut, avec les précautions de [securite.md](securite.md).

Après une coupure, ou si le programme est tué, l'envoi reprend à l'octet où il en était. Le fichier entier est vérifié à la fin ; s'il ne correspond pas, il est effacé et repris du début. Le dossier a une place maximale, réservée dès l'annonce. `Reception::nettoyer` efface les envois abandonnés.

Si la toute dernière réponse se perd, le même fichier peut arriver deux fois : celui qui le traite doit le supporter.

## Ce qu'appelle la suite

- Serveur : `Accueil` (`inviter`, `recevoir`, `attendre`, `suivre`, `permettre`, `revoquer`, `fermer`), tenu par `binome-server/src/machines.rs`. `suivre` prévient des arrivées et des départs : c'est là que les places apprendront qu'une machine est là ou éteinte.
- Machine (`binome/src/connecter.rs`) : `Inscription::nouvelle`, `Connecteur::lancer`, `relie`, `etat`, `permettre`, `arreter`.
- Les deux : `Lien::ouvrir`, `Lien::accepter`, `envoyer_jusqu_au_bout`, `Reception::recevoir`.

Les refus voyagent comme des codes (`codeInvalide`, `revoquee`, `place`…), que l'interface traduira.

## Limites

- Essayé dans un même processus, entre deux processus d'une même machine (le PC tué au milieu d'un envoi), et par un vrai WebSocket, en HTTP et derrière un relais HTTPS. **Pas essayé** entre deux vraies machines, ni par Tailscale.
- Linux et macOS dans le code ; seul Linux est essayé. Pas de Windows.
- Le connecteur ne passe pas par un proxy d'entreprise (`HTTPS_PROXY`).
- `binome connecter` se lance à la main : rien ne le relance au démarrage du PC. Une machine à part, elle, s'installe en service : [workers.md](workers.md). Sur macOS, la mémoire du PC ne se lit pas : la donner avec `--memoire`.
- La clé du PC est dans un fichier en 0600, pas encore dans le trousseau.
- Seul le registre dit si une machine est inscrite : perdre `machines.json` ou `serveur.pem` oblige à toutes les inscrire de nouveau. Ils sont à mettre dans les sauvegardes.
