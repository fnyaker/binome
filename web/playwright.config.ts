import { chromium, defineConfig } from "@playwright/test";
import { createHash } from "node:crypto";
import { mkdirSync, mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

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
const DATA = (process.env.BINOME_E2E_DATA ??= mkdtempSync(join(tmpdir(), "binome-e2e-")));
// Le moteur ne voit que les faux harness `opencode` et `qwen`, qui lit les images (e2e/harnais) : PATH et
// HOME isolés, pour que les tests ne dépendent pas de ce qui est installé.
const HARNAIS = resolve(dirname(fileURLToPath(import.meta.url)), "e2e/harnais");
const HOME = mkdtempSync(join(tmpdir(), "binome-e2e-home-"));
// Des dossiers à partager avec les agents (e2e/dossiers.spec.ts), et un dossier
// caché que le sélecteur ne doit pas montrer.
for (const dossier of ["Documents/notes", "Code", ".ssh", "Binome"]) mkdirSync(join(HOME, dossier), { recursive: true });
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
  ]),
);
// Le micro simulé de Chromium lit ce son en boucle : un la continu, que la
// détection de la parole par l'énergie prend pour de la parole.
const SON = join(VOIX, "micro.wav");
writeFileSync(SON, la(48_000, 2));
const PHRASE_DICTEE = "bonjour depuis le micro";

/** Un WAV mono 16 bits de `secondes` de la à 440 Hz. */
function la(rate: number, secondes: number): Buffer {
  const n = rate * secondes;
  const b = Buffer.alloc(44 + 2 * n);
  b.write("RIFF", 0);
  b.writeUInt32LE(36 + 2 * n, 4);
  b.write("WAVEfmt ", 8);
  b.writeUInt32LE(16, 16);
  b.writeUInt16LE(1, 20);
  b.writeUInt16LE(1, 22);
  b.writeUInt32LE(rate, 24);
  b.writeUInt32LE(rate * 2, 28);
  b.writeUInt16LE(2, 32);
  b.writeUInt16LE(16, 34);
  b.write("data", 36);
  b.writeUInt32LE(2 * n, 40);
  for (let i = 0; i < n; i++) b.writeInt16LE(Math.round(12_000 * Math.sin((2 * Math.PI * 440 * i) / rate)), 44 + 2 * i);
  return b;
}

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
    launchOptions: {
      executablePath: process.env.PW_CHROMIUM || undefined,
      // Micro simulé, accordé sans demander (e2e/voix.spec.ts).
      // Isolation des sites : le Chromium « shell » de la CI ne l'a pas par
      // défaut, un navigateur de bureau si. Sans elle, une carte qui boucle
      // fige aussi l'interface (e2e/cartes.spec.ts).
      // Partage d'écran : l'onglet lui-même, sans demander (e2e/captures.spec.ts).
      args: [
        "--site-per-process",
        // Le nom du PC dans Tailscale mène au relais de e2e/acces.spec.ts.
        "--host-resolver-rules=MAP pc.exemple.ts.net 127.0.0.3",
        // Aucun test ne sort du PC : un proxy du système n'a rien à faire ici.
        "--proxy-server=direct://",
        "--use-fake-device-for-media-stream",
        "--use-fake-ui-for-media-stream",
        `--use-file-for-fake-audio-capture=${SON}`,
        "--auto-accept-this-tab-capture",
        "--auto-select-tab-capture-source-by-title=Binome",
      ],
    },
    permissions: ["microphone"],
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
        `BINOME_CATALOGUE_MODELES=${CATALOGUE} BINOME_FAUX_TRANSCRIPTEUR="${PHRASE_DICTEE}" ` +
        `${CIBLE}/binome --port ${PORT} --port-cartes ${PORT_CARTES} --no-open --token e2e --data ${DATA}`,
      cwd: "..",
      url: `http://127.0.0.1:${PORT}/api/health`,
      timeout: 300_000,
      reuseExistingServer: false,
    },
    {
      // Le faux serveur de modèles : sert les fichiers de VOIX.
      command: `${process.execPath} e2e/faux-modeles.mjs ${PORT_MODELES} ${VOIX}`,
      url: `http://127.0.0.1:${PORT_MODELES}/sante`,
      timeout: 30_000,
      reuseExistingServer: false,
    },
  ],
});
