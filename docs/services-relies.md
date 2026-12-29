# Services reliés

L'humain relie son mail, son agenda, son Drive, Notion ou un autre service par
la page de connexion du service, dans Réglages, « Services reliés ». Il n'a pas
de jeton à copier. Les agents reçoivent alors les outils du service, quel que
soit leur harness.

## Relier

1. « Relier » : l'humain coche ce que les agents voient, dit s'ils peuvent
   écrire (non d'office) et si tous reçoivent le service (non d'office).
2. La page du service s'ouvre dans un onglet. Il y donne son accord.
3. Le service renvoie vers Binome (`/api/services/retour`) et l'écran passe à
   « Relié ».

| Service | Serveurs donnés aux agents | Avant la première fois |
| --- | --- | --- |
| Google | `gmail`, `agenda`, `drive` | un identifiant créé une fois (voir plus bas) |
| Notion | `notion` | rien |
| Autre | celui du nom choisi | l'adresse de son serveur MCP ; un identifiant si le service ne s'ouvre pas à une application inconnue |

Chaque serveur se donne aux agents comme les autres
([serveurs-mcp.md](serveurs-mcp.md)) : à tous, ou à ceux cochés dans les
réglages du projet. Il se voit et s'essaie dans « Serveurs MCP », mais ne se
modifie que dans « Services reliés ».

### Google

Google n'accepte une application inconnue qu'après une longue vérification. Il
offre depuis 2026 un « mode personnel » : l'humain crée, sur une page déjà
remplie, un identifiant qui ne marche qu'avec son propre compte. Il n'y a ni
vérification, ni accès qui expire en sept jours. Binome donne le lien et garde
l'identifiant : il ne se redemande pas. Un second compte Google demande un autre
identifiant.

Binome joint les serveurs MCP officiels de Google sur `/mcp/v1self`. Cette
adresse n'a pas les outils qui exigent une fenêtre d'accord que les harness ne
savent pas ouvrir : un agent prépare un brouillon, l'humain l'envoie.

### Depuis un autre appareil

Quand Binome est ouvert par un nom de domaine
([acces-distant.md](acces-distant.md)), le service y renvoie tout droit. Par une
simple adresse IP, que Google et d'autres refusent, il renvoie vers la machine
de Binome : la page ne s'ouvre pas sur le téléphone, et l'humain colle son
adresse dans Binome.

Seuls la machine et les appareils du propriétaire voient cette rubrique.

## Ce que voit un agent

```
harness ── pont stdio de Binome ── moteur ── https ── serveur MCP du service
                                     │
                                 trousseau
```

Le moteur ajoute l'accès : ni le harness, ni l'agent, ni le conteneur ne le
voient, et le réseau du conteneur ne s'ouvre pas. Le pont est celui de Binome,
que tous les harness savent lancer.

À chaque message, le moteur vérifie que l'agent reçoit encore le service. En
lecture seule, il ne montre et ne laisse passer que les outils que le service
déclare en lecture (`readOnlyHint`). Un outil qui ne dit rien est refusé. Chaque
appel est au journal d'audit.

Un service relié compte comme des données privées dans l'avertissement sur les
agents qui cumulent les risques ([securite.md](securite.md)) ; y écrire compte
comme une sortie.

## Garder l'accès

Une connexion par service dans le trousseau (`connexion/<service>`), jamais dans
`reglages.json` : le jeton, celui qui le renouvelle, sa fin, le compte, et de
quoi parler au service.

- Le moteur renouvelle un accès cinq minutes avant sa fin, ou quand le service
  le refuse. Un seul renouvellement à la fois : beaucoup de services n'acceptent
  un jeton qu'une fois, et coupent tout s'il revient.
- Une panne du service ne perd rien : l'accès sert jusqu'à sa fin.
- Un accès retiré se dit à l'agent et dans la rubrique : « À relier de nouveau ».
- « Délier » oublie l'accès ici, puis le rend au service s'il répond.

## Sécurité du parcours

- PKCE (S256) exigé ; une demande vaut quinze minutes et sert une fois.
- L'adresse du service qui connecte doit se nommer elle-même, et la réponse
  venir de lui (`iss`, RFC 9207) : un service ne peut pas se faire passer pour
  un autre.
- Un jeton ne part qu'en HTTPS (ou vers la machine même), jamais par une
  redirection, et seulement à l'adresse gardée dans le trousseau.
- Google : seules les parties vraiment permises sur sa page sont reliées.

## API

| Route | Effet |
| --- | --- |
| `GET /api/services` | les services, leur état, l'adresse de retour |
| `POST /api/services/{id}/relier` | `{ parties, ecriture, tous, adresse?, client? }`, rend `{ page }` |
| `DELETE /api/services/{id}/relier` | abandonne la demande en cours |
| `GET /api/services/retour` | le retour du service, sans jeton : son `state` l'identifie |
| `POST /api/services/coller` | `{ adresse }` : le retour, collé |
| `DELETE /api/services/{id}` | délie |
| `POST /api/projects/{id}/services/{service}/mcp?agent=` | le relais, avec le jeton de l'agent |

## Limites

- Essayé contre un faux service. Pas encore avec un vrai compte.
- Google compte les appels : 5 000 unités gratuites par jour et par identifiant.
- Un seul compte par service.
- Un outil qui met plus de 110 secondes est abandonné.
