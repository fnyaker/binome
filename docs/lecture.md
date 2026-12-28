# Lire les messages à voix haute (chantier 6)

Binome lit un message avec une voix neuronale **du PC** : rien ne part sur
Internet, sauf le téléchargement de la voix, une fois, quand l'humain le
demande. **Rien ne se lit sans qu'on l'ait voulu** : par défaut, il n'y a qu'un
bouton.

## 1. Ce que l'humain peut faire

- **Le bouton « Lire le message »**, à côté de « Copier », sur chaque message.
  Pendant la lecture il devient « Arrêter la lecture ». Sans voix installée, il
  propose d'en installer une, puis lit ce qui était demandé. Si aucune ne
  marcherait sur ce PC (ONNX Runtime absent), il dit ce qui manque à la place.
- **Lire dès que l'agent répond** (`speech` : `auto`, pour tout, un projet ou un
  agent) : la réponse se lit phrase par phrase pendant qu'elle s'écrit.
  Seule la page d'où est partie la demande lit : deux écrans ouverts ne parlent
  pas ensemble. Une page rechargée ne relit rien.
- **Dans la conversation vocale**, « Lire les réponses » (réglage `voiceReply`
  pour l'avoir d'office). Parler coupe la lecture.
- **Une voix et une vitesse par agent** : Réglages du projet, Comportement, puis
  choisir l'agent. « Essayer », dans Réglages, Voix, fait entendre la voix.

Une barre dit qui est lu et quelle phrase, avec « Arrêter ». Elle reste là quand
la conversation est repliée, ou sur une autre vue du téléphone. La lecture
s'arrête aussi dès que l'humain écrit dans un champ, dicte, ou arrête l'agent.

## 2. Ce qui se lit

Le texte du message, sans Markdown (`web/src/lecture.ts`). Un bloc de code se
résume à « Bloc de code. », un tableau à « Tableau de 3 lignes. », une adresse nue
à « un lien ». Ni la réflexion, ni les outils, ni les pictogrammes ne se lisent. Une
phrase de plus de 280 caractères se coupe à une virgule.

## 3. Quelle voix, et pourquoi

| Voix | Ce qu'il faut | Voix françaises |
| --- | --- | --- |
| **Supertonic 3** (`supertonic-3`, conseillée) | « Installer » dans Binome (401 Mo) et ONNX Runtime ≥ 1.24 sur le PC, comme pour Parakeet | 10 (5 femmes, 5 hommes), 31 langues |
| Piper, s'il est déjà là | la commande `piper-tts` ou `piper`, et des voix (`.onnx` avec `.onnx.json`) dans `~/.local/share/piper`, `piper/voices`, `piper-voices` ou `piper-tts` | selon les voix |
| Un serveur Kokoro, s'il tourne | Kokoro-FastAPI sur `127.0.0.1:8880` | 1 (`ff_siwis`) |

`auto` prend la première voix française, dans cet ordre. « Chercher des voix »
relance la détection.

**Pourquoi pas Kokoro par défaut.** Kokoro ne lit pas du texte mais des
phonèmes ; en français, ils viennent d'espeak-ng (GPL), à installer ou à
embarquer. Il n'a qu'une voix française : impossible de reconnaître les agents à
l'oreille. Piper a la même dépendance. Supertonic lit directement les
caractères : aucun phonème, aucun espeak, et il tourne sur ONNX Runtime, que
Binome savait déjà charger. La voix d'espeak elle-même n'est jamais utilisée.

**Licence.** Le code d'exemple de Supertonic est sous MIT ; ses poids sont sous
OpenRAIL-M (usage libre, commercial compris, avec une liste d'usages interdits :
tromper, nuire…). Binome ne les redistribue pas : le PC les télécharge chez leur
auteur, à une révision figée, et vérifie taille et SHA-256 (relevés le 26
décembre 2026).

**speech-dispatcher** est écarté : il joue le son sur le PC, donc rien sur un
téléphone, et sa voix habituelle est celle d'espeak.

Supertonic lit mal les chiffres français : Binome les écrit d'abord en
lettres (`binome-voix::nombres`), quand la langue est le français, choisie ou
reconnue. Dans une autre langue, ils restent en chiffres.

## 4. Réglages

| Réglage (clé JSON) | Défaut | Projet | Agent | Valeurs |
| --- | --- | --- | --- | --- |
| Lire les messages (`speech`) | `button` | oui | oui | `button`, `auto`, `off` (aucun bouton) |
| Voix qui lit (`speechVoice`) | `auto` | oui | oui | `auto`, ou l'id d'une voix (`supertonic-3:f1`) |
| Vitesse de lecture (`speechSpeed`) | 100 | oui | oui | 50 à 200 % |
| Langue lue (`speechLanguage`) | `auto` | oui | non | `auto`, ou `fr`, `en`… (Supertonic) |
| Conversation : lire les réponses (`voiceReply`) | `false` | oui | non | |

## 5. L'écho

Avec des haut-parleurs, le micro de la conversation vocale peut entendre la
lecture. Le navigateur retire l'essentiel de l'écho. En plus, la page dit au
moteur ce qui se lit (`{ type: "lecture", texte }`, puis `texte: null`) : une phrase
transcrite qui n'est que la lecture ne part pas à l'agent, et un avis le dit.
Elle a pourtant coupé la lecture : un casque l'évite.

## 6. API

`POST /api/voix/lire`, corps `{ projet?, agent?, texte, voix?, vitesse? }` : le
son, en WAV. `409` sans voix utilisable (ou si celle des réglages a disparu),
`400` pour un texte vide ou trop long, `404` pour un projet inconnu, `503` si la
voix échoue. Le moteur lit une phrase à la fois. `GET /api/voix` donne les voix
dans `voices`.

## 7. Tests

`binome-voix` (texte préparé, nombres, détection de Piper et de Kokoro avec de
faux programmes, file), `binome-server` (`tests/voix.rs`, écho dans
`tests/chat/voix.rs`), page (`lecture.test.ts`, `hautParleur.test.ts`),
navigateur (`e2e/lecture.spec.ts`, avec une fausse voix).

La vraie voix, à la demande (télécharge 590 Mo) : Supertonic lit, Whisper small
réécoute et doit retrouver les mots.

```sh
cargo test --release -p binome-voix --test lent -- --ignored supertonic
```

Relevé sur deux fils d'un serveur partagé : 0,6 s de chargement, puis 1,5 à 2,1 s
de calcul pour 3 à 4,5 s de son.

Non vérifié ici : l'avis d'une oreille humaine, un vrai Piper et un vrai serveur
Kokoro, l'écho avec de vrais haut-parleurs, Safari.
