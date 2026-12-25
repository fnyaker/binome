/// <reference types="vitest/config" />
import { copyFileSync, mkdirSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { type Plugin, defineConfig } from "vite";
import solid from "vite-plugin-solid";
import wasm from "vite-plugin-wasm";

// Les bibliothèques locales des cartes (docs/cartes.md § 3), copiées telles
// quelles de node_modules dans dist/bibliotheques : servies hors ligne par
// l'origine des cartes. Versions épinglées dans package.json.
const BIBLIOTHEQUES: [string, string][] = [
  ["chart.js/dist/chart.umd.min.js", "chart.js"],
  ["d3/dist/d3.min.js", "d3.js"],
];

function bibliotheques(): Plugin {
  return {
    name: "binome-bibliotheques",
    apply: "build",
    // Le pont est un script classique : ses noms restent dans une fonction,
    // hors de la portée globale où vit le code de la carte.
    renderChunk(code, chunk) {
      return chunk.name === "pont" ? `(() => {\n${code}\n})();\n` : null;
    },
    writeBundle(options) {
      const dir = `${options.dir ?? "dist"}/bibliotheques`;
      mkdirSync(dir, { recursive: true });
      for (const [source, nom] of BIBLIOTHEQUES) {
        copyFileSync(fileURLToPath(new URL(`./node_modules/${source}`, import.meta.url)), `${dir}/${nom}`);
      }
    },
  };
}

// Ce que le pont partage avec l'interface est copié dans /pont.js, au lieu
// d'un fichier à part qu'un script classique ne pourrait pas importer.
const COPIES_DU_PONT = ["../defiler"];

function pontSeul(): Plugin {
  return {
    name: "binome-pont-seul",
    apply: "build",
    enforce: "pre",
    async resolveId(source, importer) {
      if (!COPIES_DU_PONT.includes(source) || !importer?.endsWith("/cartes/pont-carte.ts")) return null;
      const r = await this.resolve(source, importer, { skipSelf: true });
      return r && `${r.id}?pont`;
    },
  };
}

// En développement, `npm run dev` sert l'interface sur :5173 et relaie l'API et
// le WebSocket vers le moteur Rust (lancé avec `--token dev --no-open`).
export default defineConfig({
  plugins: [solid(), wasm(), pontSeul(), bibliotheques()],
  build: {
    target: "esnext",
    outDir: "dist",
    emptyOutDir: true,
    rollupOptions: {
      // La feuille du thème est aussi une entrée : servie à /binome.css, sans
      // empreinte dans le nom, pour les cartes HTML (docs/theme.md). Le pont
      // des cartes aussi : /pont.js, un script sans import (docs/cartes.md).
      input: { index: "index.html", binome: "src/theme/binome.css", pont: "src/cartes/pont-entree.ts" },
      output: {
        entryFileNames: (e) => (e.name === "pont" ? "pont.js" : "assets/[name]-[hash].js"),
        assetFileNames: (a) =>
          a.names?.includes("binome.css") ? "binome.css" : "assets/[name]-[hash][extname]",
      },
    },
  },
  test: {
    environment: "jsdom",
    // En test, Loro se charge dans sa version Node (WebAssembly chargé sans bundler).
    alias: { "loro-crdt": fileURLToPath(new URL("./node_modules/loro-crdt/nodejs/index.js", import.meta.url)) },
    include: ["src/**/*.test.ts"],
    // Les feuilles sont vides en test, sauf les jetons lus par theme/accent.ts (`?raw`).
    css: { include: [/jetons\.css/] },
  },
  server: {
    port: 5173,
    proxy: {
      "/api": "http://127.0.0.1:7070",
      "/ws": { target: "ws://127.0.0.1:7070", ws: true },
    },
  },
});
