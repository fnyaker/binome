import { render } from "solid-js/web";

import App from "./App";
import { api, sessionToken } from "./api";
import { appliquerTexte, lireAppareil } from "./appareil";
import { suivreEcran } from "./ecran";
import { enregistrerServiceWorker } from "./pwa";
import { applyTheme, cachedTheme } from "./settings";
import { definirAccents } from "./theme/accent";
import "./styles.css";

// Le dernier thème connu est posé tout de suite, avant la réponse du moteur.
applyTheme(cachedTheme());
appliquerTexte(lireAppareil().texte);
suivreEcran(window);
sessionToken(); // retire le jeton de l'URL dès le chargement
api.settings().then(
  (s) => {
    applyTheme(s.theme);
    definirAccents({ app: s.accent });
  },
  () => {},
);
if (import.meta.env.PROD) void enregistrerServiceWorker(window);
render(() => <App />, document.getElementById("app")!);
