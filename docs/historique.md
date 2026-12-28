# Conversations importées de ChatGPT et de Claude

Retrouver dans un projet ses anciennes conversations : l'archive que chaque service remet se lit sur le PC,
se cherche avec le reste du projet et se relit dans la carte Connaissances. Rien ne part sur Internet.

## 1. Obtenir une archive

| Service | Où | À savoir |
| --- | --- | --- |
| ChatGPT | Paramètres, Gestion des données, Exporter les données ([aide](https://help.openai.com/en/articles/7260999-how-do-i-export-my-chatgpt-history-and-data)) | lien reçu par e-mail, parfois après plusieurs jours |
| Claude | Paramètres, Confidentialité, Exporter les données ([aide](https://support.claude.com/en/articles/9450526-export-your-claude-data)) | sur un ordinateur ; lien reçu par e-mail, valable 24 heures |

Le fichier se choisit tel que reçu (`.zip`), plusieurs à la fois si l'archive est en morceaux. Un
`conversations.json` seul convient aussi. Le service se reconnaît au contenu.

## 2. Ce qui est gardé

- Pour chaque conversation : titre, dates, messages de l'humain et du modèle, noms des fichiers joints, et le
  texte des pièces quand l'archive le contient. D'une conversation à plusieurs branches, la dernière suivie.
- Pas gardés : images et fichiers eux-mêmes, réflexions du modèle, appels d'outils, messages cachés.
- Réimporter ne double rien : une conversation plus récente remplace l'ancienne, les autres restent.
- Rangement : `<projet>/historique.sqlite`, créé au premier import, dans les sauvegardes
  ([sauvegardes.md](sauvegardes.md)), jamais dans un projet exporté ([partage.md](partage.md)).

## 3. Une archive n'est pas sûre

- Rien n'est extrait sur le disque : chaque conversation se lit, se range, s'oublie. Un fichier refusé ne range
  rien (une seule transaction).
- Bornes : 2 Gio reçus, 3 Gio une fois décompressés, 65 535 entrées, 256 Mio par conversation, 20 000 messages par
  conversation (les derniers), 200 000 caractères par texte (coupé entre deux mots), 100 pièces par message. Une conversation illisible est
  comptée, sans arrêter les autres.
- Le texte reste une donnée : affiché sans HTML, jamais une consigne pour un agent.
- Une valeur du coffre ([securite.md](securite.md)) est masquée dans l'index comme à l'affichage.

**Agents.** Ils ne lisent pas ces conversations tant que l'humain ne l'a pas permis, service par service, dans ce
projet. L'humain les cherche toujours toutes.

## 4. Recherche

Type `conversation` de [connaissances.md](connaissances.md), référence `conversation:<id> p.<rang du message>`. Les plus
récentes d'abord, après le projet lui-même : 150 000 passages au plus sur les 200 000 de l'index ; la
carte dit ce qui n'a pas trouvé de place. Ces conversations restent dans la liste et se relisent.

## 5. Écran

Onglet « ChatGPT et Claude » de la carte Connaissances. Vide, il dit où demander chaque archive. Ensuite : par service,
le nombre et la période, « Lisibles par les agents », « Effacer » ; puis la liste, les plus récentes
d'abord. Une conversation s'ouvre au message cherché, cent messages à la fois. Effacer ne touche pas les
sauvegardes déjà faites. Un projet archivé ou en lecture seule se lit, sans rien changer.

## 6. API

Sous `/api/projects/{id}/historique` :

```ts
type Service = "chatgpt" | "claude";
type Fiche = { id: number; service: Service; titre: string; cree: string; modifie: string; messages: number };
```

| Route | Rôle |
| --- | --- |
| `GET` | `{ service, importe, agents, conversations, messages, du, au }[]` |
| `POST` (le fichier) | `{ neuves, misesAJour, connues, vides, illisibles }` |
| `PUT services/{service}` `{ agents }` | 204 |
| `DELETE services/{service}` | 204 |
| `GET conversations?apres=` | `Fiche[]`, 50 au plus |
| `GET conversations/{id}?de=` | `Fiche` et `{ de, suite: { humain, quand, texte, pieces: { nom, texte }[] }[] }`, 100 messages au plus |

Refus, avec leur raison en texte : 400 (fichier), 403 (projet archivé ou en lecture seule), 404.
