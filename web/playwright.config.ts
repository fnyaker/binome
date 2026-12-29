import { chromium, defineConfig } from "@playwright/test";
import { createHash } from "node:crypto";
import { mkdirSync, mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

import { options, son } from "./e2e/navigateur";
import { plugin, propose } from "./e2e/plugin-faux";

// Test d'intégration navigateur : deux onglets sur le vrai moteur Rust.
// Le moteur embarque web/dist : lancer `npm run build` avant.
// Trois ports de suite : le moteur, les faux modèles, les cartes
// (docs/cartes.md). `BINOME_E2E_PORT` en choisit d'autres : deux suites
// tournent alors ensemble, chacune avec son moteur et ses données.
const PORT = Number(process.env.BINOME_E2E_PORT || 7171);
const PORT_CARTES = PORT + 2;
// Le dossier des données est partagé avec les tests (e2e/fichiers.spec.ts
// écrit dans le dossier de travail d'un projet) : la configuration est relue
// par chaque processus de test, qui hérite de l'environnement du premier.
const neuf = !process.env.BINOME_E2E_DATA;
const DATA = (process.env.BINOME_E2E_DATA ??= mkdtempSync(join(tmpdir(), "binome-e2e-")));
// Les tests lisent les textes français, et certains appellent le moteur avant d'ouvrir un onglet.
if (neuf) writeFileSync(join(DATA, "reglages.json"), JSON.stringify({ language: "fr" }));
// Le moteur ne voit que les faux harness `opencode` et `qwen`, qui lit les images (e2e/harnais) : PATH et
// HOME isolés, pour que les tests ne dépendent pas de ce qui est installé.
const HARNAIS = resolve(dirname(fileURLToPath(import.meta.url)), "e2e/harnais");
// Les tests y règlent le faux npm (e2e/harness.spec.ts) : comme DATA, le même
// pour tous les processus, et garni une seule fois.
const garnir = !process.env.BINOME_E2E_HOME;
const HOME = (process.env.BINOME_E2E_HOME ??= mkdtempSync(join(tmpdir(), "binome-e2e-home-")));
if (garnir) {
  // Des dossiers à partager avec les agents (e2e/dossiers.spec.ts), et un dossier
  // caché que le sélecteur ne doit pas montrer.
  for (const dossier of ["Documents/notes", "Code", ".ssh", "Binome", ".depots"]) mkdirSync(join(HOME, dossier), { recursive: true });
  // Des images de conteneurs déjà là : deux de Binome, dont une prise, et une qui
  // n'est pas à lui (e2e/entretien.spec.ts).
  mkdirSync(join(HOME, ".faux-podman"));
  writeFileSync(
    join(HOME, ".faux-podman", "images"),
    "localhost/binome-codex:0123456789ab 1850000000\nlocalhost/binome-recettes:ba9876543210 2400000000\ndocker.io/library/postgres:16 430000000\n",
  );
  writeFileSync(join(HOME, ".faux-podman", "images-prises"), "localhost/binome-recettes:ba9876543210\n");
}

// Binaires construits par cargo : chemins absolus, `CARGO_TARGET_DIR` éventuel
// compris (relatif à la racine du dépôt, où cargo est lancé).
const RACINE = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const CIBLE = resolve(RACINE, process.env.CARGO_TARGET_DIR || "target", "debug");
// Le faux `podman` de e2e/harnais fait passer les agents par le chemin « conteneur » :
// `binome-mcp` y est le pont Node de l'image, lancé avec le Node de Playwright.
const MCP_JS = resolve(RACINE, "crates/binome-agents/src/binome-mcp.js");

// Voix (e2e/voix.spec.ts) : un faux modèle servi en local, un catalogue qui
// ne contient que lui, et un faux moteur qui répond toujours la même phrase.
// Rien ne part sur Internet.
const PORT_MODELES = PORT + 1;
const VOIX = mkdtempSync(join(tmpdir(), "binome-e2e-voix-"));
const FAUX_MODELE = Buffer.alloc(300_000, "faux modèle ");
writeFileSync(join(VOIX, "ggml-faux.bin"), FAUX_MODELE);
const CATALOGUE = join(VOIX, "catalogue.json");
writeFileSync(
  CATALOGUE,
  JSON.stringify([
    {
      id: "faux",
      name: "Faux modèle",
      engine: "whisper",
      usage: "transcription",
      languages: "toutes",
      license: "MIT",
      page: `http://127.0.0.1:${PORT_MODELES}/`,
      why: "Pour le test navigateur.",
      files: [
        {
          name: "ggml-faux.bin",
          url: `http://127.0.0.1:${PORT_MODELES}/ggml-faux.bin`,
          size: FAUX_MODELE.length,
          sha256: createHash("sha256").update(FAUX_MODELE).digest("hex"),
        },
      ],
    },
    // Celui de la recherche par le sens (e2e/connaissances.spec.ts) : proposé, jamais installé.
    {
      id: "sens-faux",
      name: "Faux modèle de sens",
      engine: "granite",
      usage: "sens",
      languages: "toutes",
      license: "Apache-2.0",
      page: `http://127.0.0.1:${PORT_MODELES}/`,
      why: "Pour le test navigateur.",
      files: [
        {
          name: "model.safetensors",
          url: `http://127.0.0.1:${PORT_MODELES}/ggml-faux.bin`,
          size: FAUX_MODELE.length,
          sha256: createHash("sha256").update(FAUX_MODELE).digest("hex"),
        },
      ],
    },
    // La voix qui lit les messages (e2e/lecture.spec.ts).
    {
      id: "lecture",
      name: "Fausse voix",
      engine: "supertonic",
      usage: "lecture",
      languages: "31",
      license: "OpenRAIL-M",
      page: `http://127.0.0.1:${PORT_MODELES}/`,
      why: "Pour le test navigateur.",
      files: [
        {
          name: "tts.json",
          url: `http://127.0.0.1:${PORT_MODELES}/ggml-faux.bin`,
          size: FAUX_MODELE.length,
          sha256: createHash("sha256").update(FAUX_MODELE).digest("hex"),
        },
      ],
    },
  ]),
);
// Les plugins proposés (e2e/plugins.spec.ts), servis au même endroit : un par thème.
const PROPOSES = join(VOIX, "plugins.json");
const LOIN = ["loin-encre", "loin-papier"];
for (const nom of LOIN) writeFileSync(join(VOIX, `${nom}.binome-plugin`), plugin(nom, nom));
writeFileSync(PROPOSES, JSON.stringify(LOIN.map((nom) => propose(nom, `http://127.0.0.1:${PORT_MODELES}/${nom}.binome-plugin`))));
// Le micro simulé de Chromium lit ce son en boucle : un la continu, que la
// détection de la parole par l'énergie prend pour de la parole.
const SON = join(VOIX, "micro.wav");
writeFileSync(SON, son(48_000, [[2, true]]));
const PHRASE_DICTEE = "bonjour depuis le micro";

export default defineConfig({
  testDir: "e2e",
  timeout: 30_000,
  fullyParallel: false,
  // Un seul moteur sert toute la suite et plusieurs fichiers réécrivent les
  // réglages de l'application : en parallèle, l'un efface ce que l'autre vient
  // d'écrire. On les passe donc l'un après l'autre.
  workers: 1,
  reporter: process.env.CI ? "github" : "list",
  use: {
    baseURL: `http://127.0.0.1:${PORT}`,
    trace: "off",
    locale: "fr-FR",
    screenshot: "only-on-failure",
    launchOptions: {
      executablePath: process.env.PW_CHROMIUM || undefined,
      args: options(SON),
    },
    permissions: ["microphone"],
    // Une page qu'il tient échappe parfois à `page.route` : les réponses
    // simulées n'arrivent pas. telephone.spec.ts, qui l'essaie, le garde.
    serviceWorkers: "block",
  },
  // Toute la suite passe dans les deux thèmes : le réglage par défaut (Système)
  // suit le navigateur, sombre (Encre) puis clair (Papier).
  projects: [
    { name: "encre", use: { colorScheme: "dark" } },
    { name: "papier", use: { colorScheme: "light" } },
  ],
  webServer: [
    {
      // La compilation garde l'environnement d'origine (cargo introuvable sinon) ;
      // seul le moteur lancé ensuite reçoit l'environnement restreint.
      command:
        `cargo build -q -p binome -p binome-agents --bins && ` +
        `env -i PATH=${HARNAIS}:/usr/bin:/bin HOME=${HOME} BINOME_FAUX_HARNESS=${CIBLE}/binome-faux-harness ` +
        `BINOME_CHROMIUM=${process.env.PW_CHROMIUM || chromium.executablePath()} BINOME_NODE=${process.execPath} BINOME_MCP_JS=${MCP_JS} BINOME_TROUSSEAU=memoire ` +
        `BINOME_MAJ_NPM=http://127.0.0.1:${PORT_MODELES}/npm BINOME_MAJ_GITHUB=http://127.0.0.1:${PORT_MODELES}/github BINOME_MAJ_PLUGINS=http://127.0.0.1:${PORT_MODELES}/plugins ` +
        `BINOME_GITHUB_API=http://127.0.0.1:${PORT_MODELES}/github-api ` +
        `BINOME_SONNERIE=http://127.0.0.1:${PORT_MODELES}/sonner/ ` +
        `BINOME_CATALOGUE_MODELES=${CATALOGUE} BINOME_PLUGINS_PROPOSES=${PROPOSES} BINOME_FAUX_TRANSCRIPTEUR="${PHRASE_DICTEE}" ` +
        `${CIBLE}/binome --port ${PORT} --port-cartes ${PORT_CARTES} --no-open --token e2e --data ${DATA}`,
      cwd: "..",
      url: `http://127.0.0.1:${PORT}/api/health`,
      timeout: 300_000,
      reuseExistingServer: false,
    },
    {
      // Le faux serveur de modèles : sert les fichiers de VOIX.
      command: `${process.execPath} e2e/faux-modeles.mjs ${PORT_MODELES} ${VOIX} ${HOME}/.depots`,
      url: `http://127.0.0.1:${PORT_MODELES}/sante`,
      timeout: 30_000,
      reuseExistingServer: false,
    },
  ],
});
