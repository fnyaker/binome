# Prévenir un appareil, Binome fermé

Le téléphone sonne quand un agent a fini ou attend l'humain, même verrouillé, même Binome fermé. Toucher la notification ouvre la demande. **Éteint par défaut**, et propre à chaque appareil. Ce qui prévient page ouverte, sans Internet, est dans [telephone.md](telephone.md).

## 1. L'allumer

Réglages, « Appareils », « Même quand Binome est fermé », sur l'appareil à prévenir. Le navigateur demande sa permission à ce moment-là. « Essayer » envoie une notification tout de suite. Éteindre désabonne le navigateur et efface l'abonnement du moteur ; éteindre « Me prévenir… » éteint les deux.

| | Il faut |
| --- | --- |
| Android | Chrome, Edge ou Firefox ; installer Binome n'est pas obligatoire |
| iPhone, iPad | iOS 16.4 ou plus, Binome posé sur l'écran d'accueil et ouvert de là |
| Ordinateur | un navigateur qui tourne, même sans page Binome |

L'appareil doit joindre Binome en HTTPS ([acces-distant.md](acces-distant.md)). Le moteur, lui, doit tourner et avoir Internet.

## 2. Ce qui sonne

- Ce qui est neuf sous « T'attend » et « A échoué » du centre de notifications ([notifications.md](notifications.md) § 1), avec la même phrase ;
- « Assistant et Relecteur ont fini. » : une seule fois, quand plus aucun agent du projet ne travaille depuis 2 secondes. Un sous-agent ne compte pas.

Le moteur regarde les projets ouverts chaque seconde, et les relit quand un agent ou une demande a bougé, sinon toutes les 20 secondes. Ce qui était déjà là quand on allume, ou quand un projet s'ouvre, ne sonne pas. Un appareil dont l'écran montre Binome ne sonne pas : sa page le dit au moteur, et le dédit quand elle se cache. Les autres sonnent. Un appareil qui sonne ainsi n'a plus les notifications de la page : la même chose sonnerait deux fois.

## 3. Ce qui sort, et qui le voit

Une notification passe par le service du navigateur : Google (Chrome), Apple (Safari), Mozilla (Firefox) ou Microsoft (Edge). C'est la seule façon de réveiller un téléphone.

- **Le contenu est chiffré** pour ce navigateur seul (Web Push, RFC 8291), avec une clé neuve à chaque envoi, et complété pour que sa longueur ne dise rien. Même déchiffré, il ne nomme que le projet et l'agent, le flux ou la carte ; jamais un message, une commande, un fichier. Les secrets du coffre y sont masqués.
- **Le service voit** : quel navigateur sonne, quand, si c'est pressé, la taille arrondie, l'adresse Internet du moteur, et une empreinte qui remplace une notification pas encore remise par la suivante du même sujet.
- Le moteur n'écrit qu'aux adresses de ces quatre services, en HTTPS : un appareil ne peut pas lui faire appeler autre chose.
- `.sonnerie.json`, dans le dossier des projets, garde la clé de Binome et les abonnements, lisible par l'humain seul. Retirer un appareil efface le sien. L'accès distant fermé, aucun appareil ne sonne.

Un appareil éteint reçoit ce qui a moins de 24 heures. Un service en panne est réessayé après 5 secondes, puis une minute. S'il refuse, le réglage le dit. S'il ne connaît plus le navigateur, l'abonnement est effacé, et refait quand Binome se rouvre sur l'appareil.

## 4. Le code

| Où | Quoi |
| --- | --- |
| `crates/binome-server/src/sonner/chiffre.rs` | le chiffrement et la signature (RFC 8291, 8188, 8292), sur *ring* |
| `…/sonner/guet.rs` | ce qui vaut de sonner, une fois chaque chose |
| `…/sonner/mod.rs` | abonnements, envois, routes |
| `web/src/sonnerie.ts`, `web/public/sw.js` | s'abonner ; recevoir et ouvrir |

Routes : `GET /api/sonnerie` (la clé, les abonnements de cet appareil), `PUT` (`{ adresse, p256dh, auth }`), `DELETE` (`{ adresse }`), `POST /api/sonnerie/essai`. Un appareil ne voit et ne change que les siens. `BINOME_SONNERIE` permet un faux service, pour les tests.

## Limites

- Essayé avec un faux service et l'exemple de la RFC, **pas encore avec un vrai téléphone** ni les vrais services.
- Une réponse donnée en moins d'une seconde peut sonner jusqu'à 20 secondes plus tard.
- Une demande réglée ailleurs laisse sa notification à l'écran jusqu'à ce qu'on la touche ou l'écarte.
- Si l'application est tuée sans prévenir, l'appareil reste muet 30 secondes au plus, et ce qui arrive pendant ce temps ne sonne pas.
