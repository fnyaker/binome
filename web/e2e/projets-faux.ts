// Le moteur simulé des modèles de projet (docs/modeles-de-projet.md § 6), pour
// e2e/projets-modeles.spec.ts : le contrat de l'API, sans rien composer pour de vrai.

import type { Page, Route } from "@playwright/test";

import type { BoitePlan, ModeleProjet, OptionProjet, Plan, Recu } from "../src/projets";

const opt = (id: string, nom: string, description: string, plus: Partial<OptionProjet> = {}): OptionProjet => ({
  id, nom, description, coche: false, agents: [], flux: [], reglages: [], options: [], ...plus,
});

export const MODELES: ModeleProjet[] = [
  {
    id: "logiciel", nom: "Conception logicielle", version: 1, livre: true,
    description: "Du besoin au code vérifié.",
    options: [
      opt("code", "Code et Git", "Les fichiers du projet, leurs versions et les commits.", { coche: true }),
      opt("apercu", "Aperçu de l'application", "L'application en marche, dans les trois tailles d'écran.", { coche: true }),
      opt("architecture", "Architecture", "Les composants et leurs échanges, en diagrammes.", { coche: true }),
      opt("qualite", "Qualité", "Vérifie chaque changement avant de le rendre.", { flux: ["Vérification"] }),
      opt("relecteur", "Agent relecteur", "Relit le travail des autres agents.", { agents: ["Relecteur"] }),
    ],
  },
  {
    id: "hardware", nom: "Conception hardware", version: 1, livre: true,
    description: "Un appareil, de l'idée au prototype.",
    options: [
      opt("electronique", "Électronique", "Schéma, circuit, nomenclature et brochage, reliés.", {
        coche: true,
        options: [
          opt("signaux", "Simulation des signaux", "De quoi recevoir les courbes d'un simulateur. Binome n'en embarque aucun."),
          opt("rf", "Simulation RF", "Adaptation, gain et rayonnement, une fois ton simulateur branché."),
        ],
      }),
      opt("mecanique", "Mécanique et assemblage 3D", "La pièce en 3D et ses cotes.", {
        coche: true,
        options: [opt("thermique", "Simulation thermique", "Températures et points chauds."), opt("fluides", "Simulation de fluides", "Débits et pertes de charge.")],
      }),
      opt("firmware", "Firmware", "Le brochage reçu et les relevés en direct.", { coche: true }),
    ],
  },
  {
    id: "jeu", nom: "Jeu vidéo", version: 1, livre: true,
    description: "Des idées à la version jouable.",
    options: [opt("conception", "Conception", "Idées, règles et niveaux.", { coche: true }), opt("graphismes", "Graphismes et sons", "Les images et les sons à produire.")],
  },
  {
    id: "apprentissage", nom: "Apprentissage", version: 1, livre: true,
    description: "Un plan, des séances, un suivi.",
    options: [opt("plan", "Plan et suivi", "Les séances et ce qui reste à revoir.", { coche: true })],
  },
  {
    id: "carte-capteurs", nom: "Carte capteurs", version: 2, livre: false,
    description: "Notre base pour une carte de mesure.",
    options: [opt("mesures", "Mesures", "", { coche: true })],
  },
];

type Dedans = [genre: BoitePlan["genre"], titre: string, modele: string | null, plan?: Plan];
const TAILLES: Record<string, [number, number]> = {
  kanban: [760, 440], electronique: [700, 480], tableau: [560, 360], graphique: [560, 360], "vue-3d": [640, 460], code: [900, 640], apercu: [760, 560], diagramme: [560, 400],
};
/** Des rangées de 1900 de large, comme le moteur. */
function plan(contenu: Dedans[]): Plan {
  let [x, y, haut, largeur] = [40, 40, 0, 0];
  const boites = contenu.map(([genre, titre, modele, dedans = null as Plan | null]) => {
    const [w, h] = genre === "note" ? [220, 140] : genre === "canevas" ? [220, 130] : (TAILLES[modele!] ?? [360, 240]);
    if (x > 40 && x + w > 1900) [x, y, haut] = [40, y + haut + 24, 0];
    const b = { x, y, w, h, genre, titre, modele, plan: dedans };
    x += w + 24;
    haut = Math.max(haut, h);
    largeur = Math.max(largeur, x + 16);
    return b;
  });
  return { largeur, hauteur: y + haut + 40, boites };
}

export function composer(modele: string, options: string[]): Plan {
  const a = (o: string) => options.includes(o);
  const si = (o: string, ...d: Dedans[]) => (a(o) ? d : []);
  if (modele === "logiciel")
    return plan([
      ["note", "But, utilisateurs, limites", null],
      ["carte", "Tâches", "kanban"],
      ...si("code", ["carte", "Code", "code"]),
      ...si("apercu", ["carte", "Aperçu", "apercu"]),
      ...si("architecture", ["canevas", "Architecture", null, plan([["note", "Commence par les composants", null], ["carte", "Composants", "diagramme"], ["carte", "Échanges", "diagramme"]])]),
      ...si("qualite", ["carte", "Flux", "flux"]),
    ]);
  if (modele === "hardware")
    return plan([
      ["note", "But de l'appareil, contraintes, budget", null],
      ["carte", "Tâches", "kanban"],
      ...si("electronique", [
        "canevas", "Électronique", null,
        plan([
          ["note", "Donne leur fichier KiCad aux cartes", null], ["carte", "Schéma", "electronique"], ["carte", "Circuit", "electronique"],
          ["carte", "Nomenclature", "tableau"], ["carte", "Brochage", "tableau"],
          ...si("electronique/signaux", ["canevas", "Simulation des signaux", null, plan([["note", "Demande une courbe à l'agent", null], ["carte", "Courbes", "graphique"], ["carte", "Paramètres", "tableau"]])]),
          ...si("electronique/rf", ["canevas", "Simulation RF", null, plan([["note", "Demande l'adaptation à l'agent", null], ["carte", "Paramètres S", "graphique"], ["carte", "Paramètres", "tableau"]])]),
        ]),
      ]),
      ...si("mecanique", ["canevas", "Mécanique", null, plan([["note", "Boîtier, fixations, matériaux", null], ["carte", "Boîtier", "vue-3d"], ["carte", "Cotes du boîtier", "tableau"]])]),
      ...si("firmware", ["canevas", "Firmware", null, plan([["note", "Modules, tâches, protocole", null], ["carte", "Brochage reçu", "tableau"], ["carte", "Relevés", "graphique"]])]),
    ]);
  return plan([["note", "Par où commencer", null], ["carte", "Tâches", "kanban"], ...options.map((o): Dedans => ["carte", o, "idees"])]);
}

export const entetes = { "x-binome-token": "e2e" };

export interface Faux {
  /** « POST /api/projects/…/options », et son corps. */
  appels: { route: string; corps: any }[];
  modeles: ModeleProjet[];
  recu: Recu | null;
  /** Remplace la réponse d'une route (son chemin finit ainsi). */
  sur: Record<string, (r: Route) => Promise<void>>;
  /** Le dernier corps envoyé à une route. */
  dernier: (fin: string) => any;
}

/** Répond à la place du moteur sur les routes des modèles de projet ; le reste
 * (créer le projet, poser des cartes) passe au vrai. */
export async function simuler(page: Page, recu: Recu | null = null): Promise<Faux> {
  const faux: Faux = {
    appels: [], modeles: MODELES, recu, sur: {},
    dernier: (fin) => faux.appels.filter((a) => a.corps && a.route.endsWith(fin)).at(-1)?.corps,
  };
  const repondre = async (route: Route) => {
    const req = route.request();
    const chemin = new URL(req.url()).pathname;
    const corps = req.postDataJSON();
    faux.appels.push({ route: `${req.method()} ${chemin}`, corps });
    const fin = Object.keys(faux.sur).find((f) => chemin.endsWith(f));
    if (fin) return faux.sur[fin](route);
    if (chemin.endsWith("/apercu")) return route.fulfill({ json: composer(corps.modele, corps.options) });
    if (req.method() === "DELETE") {
      const id = decodeURIComponent(chemin.split("/").at(-1)!);
      faux.modeles = faux.modeles.filter((m) => m.id !== id);
      return route.fulfill({ status: 204 });
    }
    if (chemin === "/api/modeles-de-projet") return route.fulfill({ json: faux.modeles });
    if (chemin.endsWith("/modele-de-projet"))
      return req.method() === "GET" ? route.fulfill({ json: faux.recu }) : route.fulfill({ json: { id: "garde" } });
    if (chemin.endsWith("/options")) {
      // Ce que le moteur poserait : ici, un vrai modèle de canevas.
      const poser = chemin.replace("/options", "/modeles/livre/appareil-electronique/poser");
      const { elements } = await (await page.request.post(poser, { headers: entetes, data: { canevas: "root", x: 0, y: 0 } })).json();
      return route.fulfill({ json: { elements, agents: [], flux: [], reglages: [] } });
    }
    // POST /api/projects : le vrai moteur d'aujourd'hui ne connaît que le nom.
    return route.continue(req.method() === "POST" ? { postData: { name: corps.name } } : {});
  };
  await page.route(/\/api\/modeles-de-projet/, repondre);
  await page.route(/\/api\/projects$/, repondre);
  await page.route(/\/api\/projects\/[^/]+\/(options|modele-de-projet)$/, repondre);
  return faux;
}
