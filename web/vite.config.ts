/// <reference types="vitest/config" />
import { fileURLToPath } from "node:url";
import { defineConfig } from "vite";
import solid from "vite-plugin-solid";
import wasm from "vite-plugin-wasm";

// En développement, `npm run dev` sert l'interface sur :5173 et relaie l'API et
// le WebSocket vers le moteur Rust (lancé avec `--token dev --no-open`).
export default defineConfig({
  plugins: [solid(), wasm()],
  build: {
    target: "esnext",
    outDir: "dist",
    emptyOutDir: true,
    rollupOptions: {
      // La feuille du thème est aussi une entrée : servie à /binome.css, sans
      // empreinte dans le nom, pour les cartes HTML (docs/theme.md).
      input: { index: "index.html", binome: "src/theme/binome.css" },
      output: {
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
