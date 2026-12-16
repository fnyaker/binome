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

Options utiles : `--port 7070`, `--data <dossier>`, `--no-open`, `--token <jeton>`.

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
| `crates/binome-server` | Serveur axum : API, WebSocket temps réel, interface embarquée, sécurité locale |
| `crates/binome` | Le binaire : options, ouverture du navigateur |
| `web/` | Interface SolidJS + TypeScript, Loro en WebAssembly |

## État

Jalon **M0 (socle)** : projets, sections, documents, canevas de notes et sous-canevas, synchronisation temps réel entre onglets, présence (curseurs, sélection), annuler/rétablir par acteur, journal des changements. Le jalon M1 branchera l'agent LLM dans le canevas.
