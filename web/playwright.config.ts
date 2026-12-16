import { defineConfig } from "@playwright/test";
import { mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

// Test d'intégration navigateur : deux onglets sur le vrai moteur Rust.
// Le moteur embarque web/dist : lancer `npm run build` avant.
const PORT = 7171;
const DATA = mkdtempSync(join(tmpdir(), "binome-e2e-"));

export default defineConfig({
  testDir: "e2e",
  timeout: 30_000,
  fullyParallel: false,
  reporter: process.env.CI ? "github" : "list",
  use: {
    baseURL: `http://127.0.0.1:${PORT}`,
    trace: "off",
    launchOptions: { executablePath: process.env.PW_CHROMIUM || undefined },
  },
  webServer: {
    command: `cargo run -q -p binome -- --port ${PORT} --no-open --no-agents --token e2e --data ${DATA}`,
    cwd: "..",
    url: `http://127.0.0.1:${PORT}/api/health`,
    timeout: 300_000,
    reuseExistingServer: false,
  },
});
