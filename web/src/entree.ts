// La page commence par sa langue, que le moteur écrit dans <html lang>
// (docs/langues.md) : les textes des modules se lisent dès leur chargement.
import { sessionToken } from "./jeton";
import { ouvrirLangue } from "./langues/langue";

// Avant toute attente : la page peut être quittée ou dupliquée aussitôt.
sessionToken();
await ouvrirLangue(document.documentElement.lang);
await import("./main");
