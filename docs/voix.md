# Saisie vocale (chantier 5)

L'humain parle, le texte arrive dans le champ du fil. **Binome transcrit
lui-même par défaut** : le navigateur capte le micro, le moteur Rust transcrit
avec un modèle installé sur le PC. Les outils de dictée du PC (VoxType,
hyprwhspr, Superwhisper…) servent de repli. **Rien ne part sur Internet**, sauf
le téléchargement d'un modèle que l'humain a demandé, depuis l'adresse figée du
catalogue.

## 1. Parcours

1. Dans le champ du fil, le bouton « Dicter » ouvre le micro : un appui bref
   l'ouvre et un second l'arrête, un appui maintenu l'arrête en le relâchant. La
   touche « maintenir pour parler » (`Ctrl+Space` par défaut) fait de même au
   clavier, et rouvre le panneau du fil s'il est replié. Échap, ou « Annuler », jette ce qui est dit. Sur téléphone, c'est le
   gros bouton du pouce, en bas de l'écran.
2. Le navigateur enregistre avec `MediaRecorder`, décode l'enregistrement
   (code natif du navigateur) et l'envoie au moteur en WAV mono, à 16 kHz.
3. Le moteur (crate `binome-voix`, en Rust) mélange les canaux en mono,
   rééchantillonne à 16 kHz, repère la parole (détection d'activité vocale),
   découpe en morceaux de 30 secondes au plus et transcrit chaque morceau.
4. Le texte s'insère **à la place du curseur, sans être envoyé** (réglage
   « Envoyer le message aussitôt dicté », non par défaut). Sans parole entendue,
   rien n'est inséré et un message le dit ; un micro refusé ou absent aussi, avec
   quoi faire.

**Réseau coupé** (le téléphone en marchant) : la dictée est gardée sur l'appareil
(`web/src/attente.ts`, cache `binome-dictees` du navigateur), le compositeur
montre combien attendent, et chacune part une seule fois quand Binome répond de
nouveau, même avec deux onglets ouverts. Son texte arrive dans le champ, à
relire : une dictée gardée ne s'envoie jamais seule. « Jeter » les efface.

Sans modèle installé, « Dicter » comme « Converser » ouvrent une proposition : installer un modèle du
catalogue (taille, langues, licence, avec la progression du téléchargement), ou
utiliser l'outil de dictée du PC détecté, avec son raccourci (et un bouton qui
le déclenche quand sa commande est pilotable). Quand aucun modèle ne marcherait
sur ce PC, elle dit ce qui manque, sans rien proposer à télécharger.

Pourquoi pas de WebAssembly dans la page : le seul calcul côté page est le
décodage de l'enregistrement (Opus dans WebM), que le navigateur fait déjà en
code natif ; tout le reste (mélange, rééchantillonnage, détection de la parole,
transcription) est fait en Rust dans le moteur. Un module WASM ajouterait une
chaîne de construction pour quelques lignes d'empaquetage WAV.

## 2. Réglages

Dans l'interface : Réglages, rubrique « Voix » ; ceux qu'un projet peut
remplacer sont aussi dans ses réglages, rubrique « Comportement ».

Tous les réglages suivent l'héritage de [securite.md](securite.md) : le projet
remplace ou hérite de l'application.

| Réglage (clé JSON) | Application (défaut) | Projet | Agent | Valeurs |
| --- | --- | --- | --- | --- |
| Moteur de transcription (`voiceEngine`) | `binome` | oui | non | `binome` (le moteur transcrit), `tool` (outil de dictée du PC), `off` (pas de micro) |
| Modèle (`voiceModel`) | `auto` | oui | non | `auto` (le premier installé, dans l'ordre du catalogue), ou l'identifiant d'un modèle |
| Langue (`voiceLanguage`) | `auto` | oui | non | `auto` (détectée), ou un code ISO 639-1 (`fr`, `en`…) |
| Envoi automatique (`voiceAutoSend`) | `false` | oui | non | `true` : le texte transcrit part tout de suite |
| Touche « maintenir pour parler » (`voiceShortcut`) | `Ctrl+Space` | non | non | un raccourci avec Ctrl, Alt ou Meta |
| Dossier des modèles (`modelsDir`) | absent : `~/Binome/modeles` | non | non | chemin absolu |

Au niveau de l'agent, ces réglages n'ont pas de sens : le champ du fil
s'adresse à un ou plusieurs agents à la fois. Un agent qui les porte est refusé
à l'enregistrement (« le réglage voiceEngine n'existe pas pour un agent »). Un
agent peut en revanche avoir sa voix et sa vitesse de lecture
([lecture.md](lecture.md)).

Vérifications : `voiceLanguage` vaut `auto` ou deux ou trois lettres
minuscules ; `voiceModel` vaut `auto` ou un identifiant (lettres minuscules,
chiffres, `-`, `_`, `.`, `:`) ; `modelsDir` est un chemin absolu.

## 3. Outils de dictée du PC

Même mécanique que la détection des harness (`PATH`, puis les dossiers
d'installation usuels du dossier personnel). La liste est **une donnée**,
`crates/binome-voix/src/outils.json`, pas du code :

| Outil (`id`) | Reconnu par | Service utilisateur | Raccourci affiché | Pilotable |
| --- | --- | --- | --- | --- |
| VoxType (`voxtype`) | `voxtype` | `voxtype` | lu dans `~/.config/voxtype/config.toml` (`[hotkey]`, s'il est activé) | oui : `voxtype record toggle` |
| hyprwhspr (`hyprwhspr`) | `hyprwhspr` | `hyprwhspr` | celui du compositeur | non |
| omarchy-cmd-dictate (`omarchy-dictate`) | `omarchy-cmd-dictate` | — | celui d'Omarchy | non |
| Superwhisper (`superwhisper`) | `superwhisper` et `~/.config/superwhisper` | — | celui de Superwhisper | non |
| Hex (`hex`) | `hex` et `~/.config/hex` (le nom `hex` est courant : la configuration est exigée) | — | celui de Hex | non |

**Fonctionnel** veut dire : le binaire répond à `--version`, et pour un
service, `systemctl --user is-active <service>` répond `active`. Ces outils
écrivent là où se trouve le curseur : en mode `tool`, le bouton « Dicter » met
le curseur dans le champ, puis déclenche l'outil s'il est pilotable, sinon
rappelle son raccourci. Avec la touche « maintenir pour parler », l'outil est
déclenché à l'appui et de nouveau au relâchement.

## 4. Modèles

### Catalogue

Le catalogue est figé dans Binome, **en données** :
`crates/binome-voix/src/modeles.json` (remplaçable par le fichier que donne la
variable `BINOME_CATALOGUE_MODELES`, ce que fait le test navigateur). Chaque
fichier y a son adresse (une révision précise du dépôt, pas une branche), sa
taille et son empreinte SHA-256, relevées le 20 décembre 2026 sur l'API de
Hugging Face (l'empreinte LFS est le SHA-256 du fichier) :

| Modèle (`id`) | Moteur | Taille | Langues | Licence | Pourquoi |
| --- | --- | --- | --- | --- | --- |
| Parakeet TDT 0.6B v3, int8 (`parakeet-tdt-0.6b-v3`) | `parakeet` | 660 Mo (3 fichiers) | 25 langues européennes | CC-BY-4.0 (NVIDIA, export ONNX istupakov) | rapide sur processeur, ponctuation, 5,15 % d'erreurs en français (FLEURS) |
| Whisper large-v3-turbo, q5_0 (`whisper-large-v3-turbo`) | `whisper` | 574 Mo | une centaine | MIT (OpenAI, conversion ggml) | le plus de langues |
| Whisper small, q5_1 (`whisper-small`) | `whisper` | 190 Mo | une centaine | MIT | petit PC |
| Whisper tiny, q5_1 (`whisper-tiny`) | `whisper` | 32 Mo | une centaine | MIT | pour essayer ; sert au test lent |
| Silero VAD v6.2 (`silero-vad`) | `silero` (détection de la parole) | 0,9 Mo | toutes | MIT | repère la parole mieux que l'énergie seule |

Le même catalogue porte un modèle qui n'a rien à voir avec la voix : Granite Embedding 97M multilingue R2
(`granite-embedding-97m-r2`, moteur `granite`, usage `sens`, 220 Mo, Apache-2.0), pour la recherche par le sens
([connaissances.md](connaissances.md)). Il s'installe et se retire de même ; il ne se choisit ni pour dicter, ni pour lire.
Il porte aussi la voix qui lit les messages, Supertonic 3 ([lecture.md](lecture.md)).

Parakeet prend `encoder-model.int8.onnx`, `decoder_joint-model.int8.onnx` et
`vocab.txt` (révision `2b137cc` de `istupakov/parakeet-tdt-0.6b-v3-onnx`).
Whisper et Silero sont au format ggml de whisper.cpp (révisions `5359861` de
`ggerganov/whisper.cpp` et `9ffd54a` de `ggml-org/whisper-vad`).

### Moteurs

| Moteur | Crate | Fonction cargo | Ce qu'il faut sur le PC |
| --- | --- | --- | --- |
| `whisper` (et `silero`) | `whisper-rs` 0.16 (whisper.cpp 1.8, compilé avec le moteur) | `whisper`, active par défaut | rien |
| `parakeet` | `parakeet-rs` 0.5 sur ONNX Runtime (`ort` 2.0, chargé à l'exécution) | `parakeet`, active par défaut | ONNX Runtime ≥ 1.24 (paquet `onnxruntime`, ou `ORT_DYLIB_PATH`) |

Pourquoi ces crates : `whisper-rs` compile whisper.cpp avec cmake en une
demi-minute, sans bibliothèque système, et lit les modèles ggml que VoxType et
hyprwhspr ont souvent déjà téléchargés ; il apporte aussi Silero VAD.
`parakeet-rs` est la seule crate maintenue pour Parakeet TDT v3 ; en
chargement dynamique, ONNX Runtime n'est pas téléchargé à la compilation (la
CI ne télécharge rien). Écartées : `sherpa-rs` (bibliothèques précompilées
téléchargées à la compilation, plus mise à jour depuis 2025), `candle`
(Whisper seul, formats propres), `transcribe-rs` (réunit les deux mêmes
moteurs, avec ONNX Runtime téléchargé). Un moteur absent de la compilation,
ou ONNX Runtime introuvable, rend ses modèles « non utilisables » avec la
raison ; ils restent installables.

### Gestionnaire

- Rangement : `<dossier des modèles>/<id>/<fichier>`, le dossier étant
  `modelsDir` ou `~/Binome/modeles`.
- Installé : tous les fichiers du modèle sont là, à la bonne taille. Un fichier
  n'y prend son nom qu'une fois son empreinte vérifiée.
- Téléchargement (seulement sur demande de l'humain, `POST`) : dans
  `<fichier>.partiel` ; s'il existe déjà, Binome reprend avec
  `Range: bytes=<taille>-` (un serveur qui répond `200` fait repartir de zéro).
  À la fin, taille et SHA-256 sont vérifiés ; une empreinte fausse efface le
  fichier partiel et le dit. Un téléchargement à la fois par modèle.
- Annuler arrête le téléchargement et garde le fichier partiel (la reprise
  part de là). Supprimer efface le dossier du modèle.
- **Modèles déjà sur le PC** : les modèles ggml de Whisper (`ggml-*.bin`) et
  les dossiers Parakeet (`vocab.txt`, `encoder*.onnx`, `decoder_joint*.onnx`)
  trouvés dans les dossiers des outils (`~/.local/share/voxtype/models`,
  `~/.local/share/pywhispercpp/models`, `~/.local/share/hyprwhspr/models`)
  sont proposés tels quels, avec l'identifiant `<outil>:<nom>` ; Binome ne
  les copie ni ne les supprime.

## 5. Détection de la parole

Avant de transcrire, le moteur repère la parole, pour ne pas faire inventer de
texte au modèle sur du silence (Whisper écrit volontiers « Sous-titres réalisés
par… » sur un enregistrement vide) :

- avec Silero VAD installé (et le moteur `whisper` compilé) : Silero ;
- sinon, par l'énergie : trames de 30 ms, seuil à 12 dB au-dessus du bruit de
  fond (10e centile) et au moins à −50 dBFS, 250 ms de parole au minimum,
  silences de moins de 300 ms comblés, 200 ms de marge de chaque côté.

Les segments de parole sont regroupés en morceaux de 30 secondes au plus (un
segment plus long est coupé). Cette détection est aussi la base du mode
conversation (micro ouvert, phrases découpées sans bouton).

## 6. API

Toutes les routes exigent le jeton de session.

- `GET /api/voix?projet=<id>` : l'état pour ce projet (réglages effectifs) ou
  pour l'application (sans `projet`) :

```ts
type Voix = {
  settings: { engine: "binome" | "tool" | "off"; model: string; language: string; autoSend: boolean; shortcut: string;
              speech: "button" | "auto" | "off"; reply: boolean };
  tools: { id: string; name: string; path: string; version: string | null; working: boolean;
           service: "active" | "inactive" | null; shortcut: string | null; controllable: boolean }[];
  models: { id: string; name: string; engine: "whisper" | "parakeet" | "silero" | "granite" | "supertonic";
            usage: "transcription" | "vad" | "sens" | "lecture";
            size: number; languages: string; license: string; why: string; source: string | null;
            state: "absent" | "partial" | "installed" | "downloading" | "error";
            received: number; message: string | null; usable: boolean; reason: string | null; removable: boolean }[];
  voices: { id: string; name: string; source: string; french: boolean }[]; // lecture.md
  engines: string[];          // moteurs utilisables : "whisper", "parakeet", "silero", ou "faux" en test
  modelsDir: string;
  action: { kind: "record"; model: string } | { kind: "propose" } | { kind: "tool"; tool: string } | { kind: "off" };
};
```

- `POST /api/voix/scan` : relance la détection des outils.
- `POST /api/voix/modeles/{id}` : télécharge (ou reprend) un modèle du
  catalogue ; `202`. `DELETE /api/voix/modeles/{id}` : annule le téléchargement
  en cours, sinon supprime le modèle ; `204`.
- `GET /api/voix/modeles/progression` : flux SSE, un événement par changement,
  `{ id, state, received, total, message }` (au branchement : l'état de chaque
  téléchargement en cours).
- `POST /api/voix/transcrire?projet=<id>`, corps WAV (64 Mo au plus) :
  `{ text, heard, language, duration, elapsedMs, model }`. `409` sans modèle
  utilisable, `400` pour un audio illisible.
- `POST /api/voix/lire` : voir [lecture.md](lecture.md).
- `POST /api/voix/outils/{id}/basculer` : lance la commande pilotable de
  l'outil (`voxtype record toggle`) ; `400` s'il n'en a pas.

## 7. Tests

| Niveau | Où | Ce qui est vérifié |
| --- | --- | --- |
| Unitaires Rust | `binome-voix` | catalogue (adresses figées, tailles, empreintes), détection des outils sur un `PATH` et un `HOME` simulés (faux `systemctl`), décodage WAV, mélange, rééchantillonnage, détection de la parole, découpage, transcription avec un faux moteur, choix du modèle et de l'action |
| Intégration Rust | `binome-voix/tests/gestionnaire.rs` | téléchargement contre un faux serveur HTTP local : progression, reprise (`Range`), serveur sans reprise, empreinte fausse, annulation, suppression, modèles réutilisés |
| Intégration Rust | `binome-server/tests/voix.rs` | routes, réglages hérités, transcription d'un WAV avec le faux moteur, refus sans modèle |
| Lent (ignoré) | `cargo test -p binome-voix --release -- --ignored` | vraie transcription de `jfk.wav` (whisper.cpp) avec Whisper tiny et Silero VAD, et avec Parakeet si ONNX Runtime ≥ 1.24 est là (`ORT_DYLIB_PATH`), téléchargés à la première exécution dans `BINOME_MODELES_TEST` (défaut : `target/modeles-test`) |
| Navigateur | `web/e2e/voix.spec.ts` | micro simulé par Chromium (`--use-fake-device-for-media-stream`, qui lit un la continu généré au lancement), faux moteur (`BINOME_FAUX_TRANSCRIPTEUR`) : proposition sans modèle, installation depuis un faux serveur de modèles, dictée au bouton et à la touche, texte non envoyé |
