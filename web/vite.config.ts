/// <reference types="vitest/config" />
import { copyFileSync, cpSync, mkdirSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { type Plugin, build, defineConfig } from "vite";
import solid from "vite-plugin-solid";
import wasm from "vite-plugin-wasm";

// Les bibliothèques locales des cartes (docs/cartes.md § 3), copiées telles
// quelles de node_modules dans dist/bibliotheques : servies hors ligne par
// l'origine des cartes. Versions épinglées dans package.json.
const BIBLIOTHEQUES: [string, string][] = [
  ["chart.js/dist/chart.umd.min.js", "chart.js"],
  ["d3/dist/d3.min.js", "d3.js"],
  ["mermaid/dist/mermaid.min.js", "mermaid.js"],
  // Chargés par l'ouvrier d'occt.js, à côté de leurs licences (LGPL-2.1).
  ["occt-import-js/dist/occt-import-js.js", "occt-import-js.js"],
  ["occt-import-js/dist/occt-import-js.wasm", "occt-import-js.wasm"],
  ["occt-import-js/dist/license.occt-import-js.txt", "occt-import-js.licence.txt"],
  ["occt-import-js/dist/license.occt.txt", "occt.licence.txt"],
];

// Celles de Binome (docs/cartes.md § 3) : la source, le fichier et le nom global.
// Chacune est un script classique complet, sans morceau partagé.
const MAISON: [string, string, string][] = [
  ["src/bibliotheques/donnees.ts", "donnees.js", "Donnees"],
  ["src/bibliotheques/apprendre.ts", "apprendre.js", "Apprendre"],
  ["src/bibliotheques/plan/index.ts", "plan.js", "Plan"],
  ["src/bibliotheques/trois/index.ts", "trois.js", "Trois"],
  ["src/bibliotheques/occt.ts", "occt.js", "Occt"],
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
    async writeBundle(options) {
      const dir = `${options.dir ?? "dist"}/bibliotheques`;
      mkdirSync(dir, { recursive: true });
      for (const [source, nom] of BIBLIOTHEQUES) {
        copyFileSync(fileURLToPath(new URL(`./node_modules/${source}`, import.meta.url)), `${dir}/${nom}`);
      }
      for (const [entry, fichier, name] of MAISON) {
        await build({
          configFile: false,
          logLevel: "warn",
          publicDir: false,
          build: { target: "esnext", outDir: dir, emptyOutDir: false, lib: { entry, name, formats: ["iife"], fileName: () => fichier } },
        });
      }
    },
  };
}

// La page de l'écran d'une application à fenêtre (docs/apercu.md § 4) : noVNC
// (MPL-2.0) et le peu que Binome y ajoute, en un module servi par l'origine de
// l'aperçu, avec sa licence.
function ecran(): Plugin {
  return {
    name: "binome-ecran",
    apply: "build",
    async writeBundle(options) {
      const dir = `${options.dir ?? "dist"}/ecran`;
      await build({
        configFile: false,
        logLevel: "warn",
        publicDir: false,
        build: { target: "esnext", outDir: dir, emptyOutDir: false, lib: { entry: "src/fenetre/ecran.ts", formats: ["es"], fileName: () => "ecran.js" } },
      });
      copyFileSync(fileURLToPath(new URL("./node_modules/@novnc/novnc/LICENSE.txt", import.meta.url)), `${dir}/novnc.licence.txt`);
    },
  };
}

// Ce que pdf.js va chercher à côté de lui : tables de caractères, polices
// standard, décodeurs d'images et profils de couleurs. Copiés tels quels, avec
// leurs licences : rien ne se charge d'ailleurs.
const PDFJS = ["cmaps", "standard_fonts", "wasm", "iccs"];

function pdfjs(): Plugin {
  return {
    name: "binome-pdfjs",
    apply: "build",
    writeBundle(options) {
      for (const d of PDFJS) {
        const source = fileURLToPath(new URL(`./node_modules/pdfjs-dist/${d}`, import.meta.url));
        // Le bac à sable des scripts d'un PDF : Binome ne les lance pas.
        cpSync(source, `${options.dir ?? "dist"}/pdfjs/${d}`, { recursive: true, filter: (f) => !/quickjs/i.test(f) });
      }
    },
  };
}

// Ce que le pont partage avec l'interface est copié dans /pont.js, au lieu
// d'un fichier à part qu'un script classique ne pourrait pas importer : tout ce
// qu'il importe, de proche en proche.
function pontSeul(): Plugin {
  return {
    name: "binome-pont-seul",
    apply: "build",
    enforce: "pre",
    async resolveId(source, importer) {
      // Un catalogue n'a que lui pour lecteur : rien à copier.
      if (!/^\.(?!.*\.json$)/.test(source) || !/\/cartes\/pont-entree\.ts$|\?pont$/.test(importer ?? "")) return null;
      const r = await this.resolve(source, importer, { skipSelf: true });
      return r && `${r.id}?pont`;
    },
  };
}

// En développement, `npm run dev` sert l'interface sur :5173 et relaie l'API et
// le WebSocket vers le moteur Rust (lancé avec `--token dev --no-open`).
export default defineConfig({
  plugins: [solid(), wasm(), pontSeul(), bibliotheques(), ecran(), pdfjs()],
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
