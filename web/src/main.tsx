import { render } from "solid-js/web";

import App from "./App";
import { sessionToken } from "./api";
import "./styles.css";

sessionToken(); // retire le jeton de l'URL dès le chargement
render(() => <App />, document.getElementById("app")!);
