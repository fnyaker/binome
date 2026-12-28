// La page commence par sa langue, que le moteur écrit dans <html lang>
// (docs/langues.md) : les textes des modules se lisent dès leur chargement.
import { ouvrirLangue } from "./langues/langue";

await ouvrirLangue(document.documentElement.lang);
await import("./main");
