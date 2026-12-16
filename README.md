# Binome

Binome est une application locale où un humain et des LLM travaillent ensemble, en temps réel, sur des tâches complexes. Chaque projet a des sections, des documents et un canevas infini avec des sous-canevas. Humain et LLM y sont deux acteurs égaux : chaque modification est synchronisée en direct, attribuée et annulable.

Le moteur est écrit en Rust et sert une interface web sur `127.0.0.1`. Le document de conception complet (principes tirés de la recherche, architecture, feuille de route) est dans [docs/conception.md](docs/conception.md).

## Lancer

Prérequis : Rust 1.85 ou plus récent, Node.js 20 ou plus récent.

```sh
cd web && npm install && npm run build && cd ..
cargo run --release -p binome
```

Le moteur affiche une adresse du type `http://127.0.0.1:7070/#token=…` et ouvre le navigateur. Les projets sont rangés dans `~/Binome/projets/` (modifiable avec `--data`).

Options utiles : `--port 7070`, `--data <dossier>`, `--no-open`, `--token <jeton>`, `--no-agents`.

## Agents du PC

Au lancement, Binome cherche les agents installés et s'y connecte par le protocole [ACP](https://agentclientprotocol.com) (Agent Client Protocol). Il ne demande aucune clé d'API : chaque agent garde sa propre connexion.

| Agent | Commande cherchée | Lancement ACP |
| --- | --- | --- |
| Claude Code | `claude` | `npx -y @agentclientprotocol/claude-agent-acp` (demande Node.js) |
| Codex | `codex` | `npx -y @agentclientprotocol/codex-acp` (demande Node.js) |
| opencode | `opencode` | `opencode acp` |
| Qwen Code | `qwen` | `qwen --acp` |
| Gemini CLI, Copilot, Cursor, goose, Kimi, Kilo, Devin, Grok | `gemini`, `copilot`, `cursor-agent`, `goose`, `kimi`, `kilo`, `devin`, `grok` | option ACP propre à chacun |

Il sonde aussi les serveurs de modèles locaux compatibles OpenAI : l'IA locale d'Omarchy (`127.0.0.1:11435`, clé lue dans `~/.config/omarchy/agent-local/key`), Ollama (`11434`), LM Studio (`1234`) et llama.cpp (`8080`). L'état s'affiche sur la page d'accueil et dans la barre latérale ; `GET /api/agents` donne le détail.

Pour l'instant, Binome vérifie que chaque agent répond (poignée de main `initialize`). Les sessions de travail dans le canevas arrivent au jalon M1.

## Développer

```sh
# Terminal 1 : le moteur, avec un jeton fixe
cargo run -p binome -- --no-open --token dev

# Terminal 2 : l'interface avec rechargement à chaud sur http://localhost:5173/#token=dev
cd web && npm run dev
```

En mode debug, le moteur relit `web/dist` à chaque requête : un `npm run build` suffit pour voir l'interface à jour sans recompiler Rust.

Tests : `cargo test` (dont un test d'intégration où deux clients WebSocket et le moteur éditent le même canevas) et `cd web && npm run check`.

## Organisation

| Dossier | Rôle |
| --- | --- |
| `crates/binome-core` | Schéma du projet (document Loro), opérations typées, protocole WebSocket |
| `crates/binome-store` | Un dossier par projet : instantané Loro, index JSON, journal SQLite signé par acteur |
| `crates/binome-agents` | Détection des agents du PC (Claude Code, Codex, opencode, Qwen Code…) et des modèles locaux, poignée de main ACP |
| `crates/binome-server` | Serveur axum : API, WebSocket temps réel, interface embarquée, sécurité locale |
| `crates/binome` | Le binaire : options, ouverture du navigateur |
| `web/` | Interface SolidJS + TypeScript, Loro en WebAssembly |

## État

Jalon **M0 (socle)** : projets, sections, documents, canevas de notes et sous-canevas, synchronisation temps réel entre onglets, présence (curseurs, sélection), annuler/rétablir par acteur, journal des changements. Début du jalon **M1** : détection et connexion automatiques des agents du PC. La suite de M1 ouvrira des sessions ACP où ces agents travaillent dans le canevas.
