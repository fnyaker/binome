import { render } from "solid-js/web";

import App from "./App";
import { api, sessionToken } from "./api";
import { applyTheme, cachedTheme } from "./settings";
import { definirAccents } from "./theme/accent";
import "./styles.css";

// Le dernier thème connu est posé tout de suite, avant la réponse du moteur.
applyTheme(cachedTheme());
sessionToken(); // retire le jeton de l'URL dès le chargement
api.settings().then(
  (s) => {
    applyTheme(s.theme);
    definirAccents({ app: s.accent });
  },
  () => {},
);
render(() => <App />, document.getElementById("app")!);
