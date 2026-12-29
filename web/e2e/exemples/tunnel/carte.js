// Manifeste : { "backend": { "langage": "python" }, "tunnels": { "mesures": "direct" } }
const el = (id) => document.getElementById(id);
const crayon = el("courbe").getContext("2d");
const mesures = binome.tunnel("mesures");
const demander = () => mesures.envoyer(new Float64Array([Number(el("f").value)]));
el("f").oninput = demander;
mesures.surOuverture = demander;
mesures.surFermeture = () => { el("dit").textContent = "En attente du back-end…"; };
mesures.surMessage = (octets) => {
  const vue = new DataView(octets.buffer);
  el("dit").textContent = `${vue.getFloat64(0, true)} Hz`;
  const { width, height } = crayon.canvas;
  crayon.clearRect(0, 0, width, height);
  crayon.strokeStyle = binome.theme.couleur("accent-ink");
  crayon.beginPath();
  for (let i = 0; i < 200; i++) crayon.lineTo((i * width) / 199, (height / 2) * (1 - 0.9 * vue.getFloat32(8 + 4 * i, true)));
  crayon.stroke();
};
