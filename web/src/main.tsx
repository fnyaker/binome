import { render } from "solid-js/web";

import App from "./App";
import { doitAssocier, jetonRefuse, lireCode } from "./acces";
import { api, sessionToken } from "./api";
import { appliquerTexte, lireAppareil } from "./appareil";
import EcranAssociation from "./components/EcranAssociation";
import { suivreEcran } from "./ecran";
import { lireEssai } from "./essai";
import { garderLaPage } from "./fichiers";
import { enregistrerServiceWorker } from "./pwa";
import { applyTheme, cachedTheme } from "./settings";
import { definirAccents } from "./theme/accent";
import "./styles.css";
import "./projet.css";
import "./components/activite.css";

// Le dernier thème connu est posé tout de suite, avant la réponse du moteur.
applyTheme(cachedTheme());
appliquerTexte(lireAppareil().texte);
suivreEcran(window);
garderLaPage(window);
const code = lireCode();
const jeton = sessionToken(); // retire le jeton de l'URL dès le chargement
const essai = lireEssai(location.search);
const racine = document.getElementById("app")!;

const ouvrir = () => {
  const fermer = render(() => <App essai={essai} />, racine);
  api.settings().then(
    (s) => {
      applyTheme(essai?.theme ?? s.theme);
      definirAccents({ app: s.accent });
    },
    (e) => {
      if (!jetonRefuse(location, e)) return;
      fermer();
      demander(null, true);
    },
  );
};
/** Un appareil inconnu du PC s'associe d'abord (docs/acces-distant.md). */
const demander = (code: string | null, retire: boolean) => {
  const fermer = render(
    () => (
      <EcranAssociation
        code={code}
        retire={retire}
        onAssocie={() => {
          fermer();
          ouvrir();
        }}
      />
    ),
    racine,
  );
};

if (import.meta.env.PROD && !essai) void enregistrerServiceWorker(window);
if (doitAssocier(location, code, jeton)) demander(code, false);
else ouvrir();
