import { defineConfig } from "vite";
import solid from "vite-plugin-solid";
import wasm from "vite-plugin-wasm";

// En développement, `npm run dev` sert l'interface sur :5173 et relaie l'API et
// le WebSocket vers le moteur Rust (lancé avec `--token dev --no-open`).
export default defineConfig({
  plugins: [solid(), wasm()],
  build: { target: "esnext", outDir: "dist", emptyOutDir: true },
  server: {
    port: 5173,
    proxy: {
      "/api": "http://127.0.0.1:7070",
      "/ws": { target: "ws://127.0.0.1:7070", ws: true },
    },
  },
});
