/// <reference types="vitest/config" />
import { fileURLToPath } from "node:url";
import { defineConfig } from "vite";
import solid from "vite-plugin-solid";
import wasm from "vite-plugin-wasm";

// En développement, `npm run dev` sert l'interface sur :5173 et relaie l'API et
// le WebSocket vers le moteur Rust (lancé avec `--token dev --no-open`).
export default defineConfig({
  plugins: [solid(), wasm()],
  build: { target: "esnext", outDir: "dist", emptyOutDir: true },
  test: {
    environment: "jsdom",
    // En test, Loro se charge dans sa version Node (WebAssembly chargé sans bundler).
    alias: { "loro-crdt": fileURLToPath(new URL("./node_modules/loro-crdt/nodejs/index.js", import.meta.url)) },
    include: ["src/**/*.test.ts"],
  },
  server: {
    port: 5173,
    proxy: {
      "/api": "http://127.0.0.1:7070",
      "/ws": { target: "ws://127.0.0.1:7070", ws: true },
    },
  },
});
