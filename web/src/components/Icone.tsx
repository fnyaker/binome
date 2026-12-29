/** Le seul jeu d'icônes de l'interface (IMG-01) : traits de 1,75 sur une grille
 * de 24, à la couleur du texte. Une icône est décorative : le bouton qui la
 * porte seule a un `aria-label` et un `title`. */
const TRACES = {
  alerte: "M12 4 2.5 20h19zM12 10v4M12 17h.01",
  agent: "M5 8h14v11H5zM12 8V4M9 13v2M15 13v2M2 12v4M22 12v4",
  agrandir: "M14 4h6v6M20 4l-7 7M10 20H4v-6M4 20l7-7",
  annuler: "M9 14 4 9l5-5M4 9h10a6 6 0 0 1 0 12h-3",
  arbre: "M9 3h6v5H9zM3 16h6v5H3zM15 16h6v5h-6zM12 8v4M6 16v-4h12v4",
  arret: "M8 3h8l5 5v8l-5 5H8l-5-5V8zM9 9h6v6H9z",
  arrivee: "M6 21V4M6 5h12l-3 4 3 4H6",
  avancer: "M5 12h14M13 6l6 6-6 6",
  bifurcation: "M4 12h6M10 12c4 0 3-6 8-6h2M10 12c4 0 3 6 8 6h2M17 3l3 3-3 3M17 15l3 3-3 3",
  bouclier: "M12 3l8 3v6c0 5-3.5 8-8 9-4.5-1-8-4-8-9V6zM9 12l2 2 4-4",
  branche: "M7 4v16M7 16a8 8 0 0 0 10-7.5M7 2.5a2 2 0 1 0 0 4 2 2 0 0 0 0-4zM17 4.5a2 2 0 1 0 0 4 2 2 0 0 0 0-4zM7 17.5a2 2 0 1 0 0 4 2 2 0 0 0 0-4z",
  cadre: "M4 8h16v12H4zM4 8V4h7l2 4",
  cadenas: "M6 11h12v9H6zM8.5 11V8a3.5 3.5 0 0 1 7 0v3",
  camera: "M3 8h4l2-3h6l2 3h4v11H3zM12 10a3.5 3.5 0 1 0 0 7 3.5 3.5 0 0 0 0-7z",
  carte: "M4 5h16v14H4zM4 10h16M8 14h5",
  chevron: "m9 5 7 7-7 7",
  circuit: "M7 7h10v10H7zM10 3v4M14 3v4M10 17v4M14 17v4M3 10h4M3 14h4M17 10h4M17 14h4",
  citer: "M10 7H5v6h5zM10 13c0 2.5-1.5 4-4 4.5M19 7h-5v6h5zM19 13c0 2.5-1.5 4-4 4.5",
  cle: "M8 11a4 4 0 1 0 0 8 4 4 0 0 0 0-8zM11 12l9-9M16 7l3 3",
  cloche: "M6 16V11a6 6 0 0 1 12 0v5l2 2H4zM10 21h4",
  clavier: "M3 6h18v12H3zM7 10h.01M11 10h.01M15 10h.01M18 10h.01M7 14h.01M10 14h5M18 14h.01",
  code: "m8 7-5 5 5 5M16 7l5 5-5 5",
  coche: "m5 13 4.5 4.5L19 7",
  colonnes: "M4 4h16v16H4zM9.5 4v16M14.5 4v16",
  copier: "M9 9h11v11H9zM15 9V4H4v11h5",
  courbe: "M4 4v16h16M8 15l3-4 3 2 5-6",
  crayon: "m4 20 1-5L16 4l4 4L9 19zM14 6l4 4",
  curseur: "m5 4 14 6-6 2.5L10.5 19z",
  cube: "m12 3 8 4.5v9L12 21l-8-4.5v-9zM12 12l8-4.5M12 12 4 7.5M12 12v9",
  deplacer: "M12 3v18M3 12h18M9 6l3-3 3 3M9 18l3 3 3-3M6 9l-3 3 3 3M18 9l3 3-3 3",
  document: "M6 3h8l4 4v14H6zM14 3v4h4M9 12h6M9 16h6",
  descendre: "m6 10 6 6 6-6",
  dossier: "M3 6h6l2 3h10v10H3z",
  ecran: "M3 5h18v12H3zM8 21h8M12 17v4",
  epingle: "M9 4h6l-1 6 3 3v2H7v-2l3-3zM12 15v6",
  entretien: "M20 6.5a5 5 0 0 1-6.6 5.6L7 18.5A2.1 2.1 0 0 1 4 15.5l6.4-6.4A5 5 0 0 1 16 2.7l-2.8 2.8.6 3 3 .6z",
  envoyer: "M12 20V4M5 11l7-7 7 7",
  tournoi: "M8 4h8v5a4 4 0 0 1-8 0zM8 5H5v1a3 3 0 0 0 3 3M16 5h3v1a3 3 0 0 1-3 3M12 13v4M8 20h8M12 17v3",
  equipe: "M12 3a3 3 0 1 0 0 6 3 3 0 0 0 0-6zM12 9v5M6 14h12M6 14v2M18 14v2M6 16a2.5 2.5 0 1 0 0 5 2.5 2.5 0 0 0 0-5zM18 16a2.5 2.5 0 1 0 0 5 2.5 2.5 0 0 0 0-5z",
  fermer: "M6 6l12 12M18 6 6 18",
  fil: "M4 5h16v11H11l-5 4v-4H4z",
  fleche: "M5 19 19 5M10 5h9v9",
  flux: "M3 4h7v6H3zM14 14h7v6h-7zM10 7h4a3.5 3.5 0 0 1 3.5 3.5V14",
  horsLigne: "M3 9.5a14 14 0 0 1 4-2.4M11 6a14 14 0 0 1 10 3.5M6 13a9 9 0 0 1 4-2.2M15 11.3A9 9 0 0 1 18 13M9.5 16.3a4 4 0 0 1 5 0M12 19.5h.01M4 4l16 16",
  hublot: "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM12 7a5 5 0 1 0 0 10 5 5 0 0 0 0-10zM12 3v4M12 17v4M3 12h4M17 12h4",
  idee: "M9 18h6M10 21h4M8.5 15a6 6 0 1 1 7 0v3h-7z",
  gomme: "M9 20h11M13.5 4.5l6 6L11 19H7.5L4 15.5a1.5 1.5 0 0 1 0-2zM9 9l6 6",
  historique: "M12 4a8 8 0 1 1-7.5 5.2M4 4.5v5h5M12 8v4.5l3 2",
  image: "M4 5h16v14H4zM4 16l5-5 4 4 3-3 4 4M15 9h.01",
  journal: "M5 4h14v16H5zM9 8h6M9 12h6M9 16h3",
  largeur: "M4 5v14M20 5v14M7 12h10M10 9l-3 3 3 3M14 9l3 3-3 3",
  lecture: "M7 5l12 7-12 7z",
  lien: "M10 14a4 4 0 0 0 6 .4l3-3a4 4 0 0 0-5.7-5.7l-1.6 1.6M14 10a4 4 0 0 0-6-.4l-3 3a4 4 0 0 0 5.7 5.7l1.6-1.6",
  livre: "M12 6.5C10 5 7 4.5 3 4.5v14c4 0 7 .5 9 2 2-1.5 5-2 9-2v-14c-4 0-7 .5-9 2zM12 6.5v14",
  menu: "M4 6h16M4 12h16M4 18h16",
  micro: "M12 3a3 3 0 0 0-3 3v5a3 3 0 0 0 6 0V6a3 3 0 0 0-3-3zM5 11a7 7 0 0 0 14 0M12 18v3",
  minicarte: "M3 5h18v14H3zM12 12h6v4h-6z",
  modele: "M4 4h7v7H4zM13 4h7v7h-7zM4 13h7v7H4zM16.5 13v7M13 16.5h7",
  monter: "m6 14 6-6 6 6",
  moins: "M5 12h14",
  note: "M4 4h16v10l-6 6H4zM20 14h-6v6",
  oeil: "M2 12s4-6 10-6 10 6 10 6-4 6-10 6S2 12 2 12zM12 9.5a2.5 2.5 0 1 0 0 5 2.5 2.5 0 0 0 0-5z",
  palette: "M12 3a9 9 0 1 0 0 18c1.5 0 2-1 1.5-2.2-.6-1.5.4-2.8 2-2.8H18a3 3 0 0 0 3-3c0-5.5-4-10-9-10zM7.5 11h.01M11 7.5h.01M15.5 8.5h.01",
  pause: "M8 5v14M16 5v14",
  plan: "M4 20V4l16 16zM8 16v-3l3 3z",
  plein: "M4 9V4h5M15 4h5v5M20 15v5h-5M9 20H4v-5",
  plus: "M12 5v14M5 12h14",
  points: "M5 11.5a.5.5 0 1 0 0 1 .5.5 0 0 0 0-1zM12 11.5a.5.5 0 1 0 0 1 .5.5 0 0 0 0-1zM19 11.5a.5.5 0 1 0 0 1 .5.5 0 0 0 0-1z",
  plugin: "M10 7V5.5a2 2 0 0 1 4 0V7h5v5h-1.5a2 2 0 0 0 0 4H19v4H5V7z",
  prise: "M9 3v5M15 3v5M6 8h12v4a6 6 0 0 1-12 0zM12 18v3",
  rectangle: "M4 6h16v12H4z",
  recharger: "M20 11a8 8 0 1 0-2 6M20 4v7h-7",
  recherche: "M11 4a7 7 0 1 0 0 14 7 7 0 0 0 0-14zM16 16l5 5",
  reduire: "M20 10h-6V4M14 10l7-7M4 14h6v6M10 14l-7 7",
  reglages: "M4 7h9M19 7h1M4 17h1M11 17h9M16 4.5a2.5 2.5 0 1 0 0 5 2.5 2.5 0 0 0 0-5zM8 14.5a2.5 2.5 0 1 0 0 5 2.5 2.5 0 0 0 0-5z",
  reseau: "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM3 12h18M12 3c3 3 3 15 0 18M12 3c-3 3-3 15 0 18",
  retablir: "m15 14 5-5-5-5M20 9H10a6 6 0 0 0 0 12h3",
  retour: "M19 12H5M11 6l-6 6 6 6",
  replier: "M4 4h16v16H4zM15 4v16M8 9l3 3-3 3",
  reunion: "M4 6h2c5 0 4 6 8 6h6M4 18h2c5 0 4-6 8-6M17 9l3 3-3 3",
  signet: "M6 3h12v18l-6-5-6 5z",
  role: "M12 4a4 4 0 1 0 0 8 4 4 0 0 0 0-8zM4.5 20a7.5 7.5 0 0 1 15 0M15.5 17l1.5 1.5 3-3",
  sousCanevas: "M4 4h16v16H4zM9 9h11M9 9v11",
  stop: "M7 7h10v10H7z",
  supprimer: "M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13M10 11v5M14 11v5",
  tableau: "M4 5h16v14H4zM4 10h16M4 14.5h16M10 10v9",
  telecharger: "M12 4v11M7 10l5 5 5-5M5 20h14",
  terminal: "M3 5h18v14H3zM7 10l3 2.5L7 15M12.5 15H17",
  texte: "M5 8V5h14v3M12 5v14M9 19h6",
  tablette: "M5 3h14v18H5zM11 18h2",
  telephone: "M7 3h10v18H7zM11 18h2",
  voix: "M4 10v4M8 7v10M12 4v16M16 7v10M20 10v4",
} as const;

export type NomIcone = keyof typeof TRACES;

export default function Icone(props: { nom: NomIcone; taille?: number }) {
  return (
    <svg
      class="icone"
      width={props.taille ?? 18}
      height={props.taille ?? 18}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      stroke-width="1.75"
      stroke-linecap="round"
      stroke-linejoin="round"
      aria-hidden="true"
    >
      <path d={TRACES[props.nom]} />
    </svg>
  );
}
