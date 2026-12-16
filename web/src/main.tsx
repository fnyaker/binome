import { render } from "solid-js/web";

import App from "./App";
import { api, sessionToken } from "./api";
import { applyTheme } from "./settings";
import "./styles.css";

sessionToken(); // retire le jeton de l'URL dès le chargement
api.settings().then((s) => applyTheme(s.theme), () => {});
render(() => <App />, document.getElementById("app")!);
