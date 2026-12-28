// Un faux `binome-ecran` (crates/binome-agents/src/binome-ecran.sh) pour les
// tests, sans TigerVNC : `faux-ecran.mjs <socket> <programme> <arguments…>`.
// Il parle assez de VNC (RFB 3.8) pour noVNC et pour le moteur. L'application a
// une fenêtre tant que le fichier `fenetre` existe dans son dossier ; ce que
// l'écran reçoit s'écrit dans `evenements`. Un clic dessine un carré clair.
import { spawn } from "node:child_process";
import { appendFileSync, existsSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:net";

const [socket, programme, ...suite] = process.argv.slice(2);
if (existsSync("sans-ecran")) {
  console.error("Il manque de quoi donner un écran à l'application. Paquets Debian : tigervnc-standalone-server openbox.");
  process.exit(69);
}
const noter = (t) => appendFileSync("evenements", `${t}\n`);

let [largeur, hauteur] = [640, 400];
const clics = [];
/** Une fenêtre : un fond, une barre de titre, un bouton, les clics. */
function couleur(x, y) {
  if (clics.some(([a, b]) => Math.abs(x - a) < 14 && Math.abs(y - b) < 14)) return [255, 214, 10];
  if (y < 36) return [54, 60, 74];
  if (x > 40 && x < 220 && y > 76 && y < 120) return [96, 150, 235];
  return [238, 240, 244];
}
function image() {
  const tete = Buffer.alloc(16);
  tete.writeUInt16BE(1, 2);
  tete.writeUInt16BE(largeur, 8);
  tete.writeUInt16BE(hauteur, 10);
  const points = Buffer.alloc(largeur * hauteur * 4);
  for (let y = 0, i = 0; y < hauteur; y++) for (let x = 0; x < largeur; x++, i += 4) points.set(couleur(x, y), i);
  return Buffer.concat([tete, points]);
}
/** La taille, dite avec le pseudo-encodage ExtendedDesktopSize. */
function taille(raison) {
  const b = Buffer.alloc(4 + 12 + 4 + 16);
  b.writeUInt16BE(1, 2);
  b.writeUInt16BE(raison, 4);
  b.writeUInt16BE(largeur, 8);
  b.writeUInt16BE(hauteur, 10);
  b.writeInt32BE(-308, 12);
  b[16] = 1;
  b.writeUInt16BE(largeur, 28);
  b.writeUInt16BE(hauteur, 30);
  return b;
}

/** Ceux qui regardent : une taille demandée par l'un change l'écran de tous. */
const regards = new Set();

const serveur = createServer((s) => {
  let recu = Buffer.alloc(0);
  let etape = "version";
  let [change, demande, souple] = [true, false, false];
  const peindre = () => {
    if (!change || !demande) return;
    change = demande = false;
    s.write(image());
  };
  const regard = () => {
    if (souple) s.write(taille(2));
    change = true;
    peindre();
  };
  regards.add(regard);
  s.on("close", () => regards.delete(regard));
  /** Les octets du message qui commence `recu` ; 0 s'il en manque pour le dire. */
  const longueur = () => {
    const n = { 0: 20, 3: 10, 4: 8, 5: 6 }[recu[0]];
    if (n) return n;
    if (recu[0] === 2) return recu.length < 4 ? 0 : 4 + 4 * recu.readUInt16BE(2);
    if (recu[0] === 6) return recu.length < 8 ? 0 : 8 + Math.abs(recu.readInt32BE(4));
    if (recu[0] === 251) return recu.length < 8 ? 0 : 8 + 16 * recu[6];
    return s.destroy(), 0;
  };
  const message = (m) => {
    if (m[0] === 2) {
      for (let i = 4; i < m.length; i += 4) souple ||= m.readInt32BE(i) === -308;
      if (souple) s.write(taille(0));
    } else if (m[0] === 3) {
      demande = true;
      change ||= m[1] === 0;
      peindre();
    } else if (m[0] === 4 && m[1]) {
      noter(`touche ${m.readUInt32BE(4).toString(16)}`);
    } else if (m[0] === 5 && m[1] & 1) {
      const point = [m.readUInt16BE(2), m.readUInt16BE(4)];
      if (`${clics.at(-1)}` === `${point}`) return;
      clics.push(point);
      noter(`souris ${point.join(" ")}`);
      change = true;
      peindre();
    } else if (m[0] === 251) {
      [largeur, hauteur] = [m.readUInt16BE(2), m.readUInt16BE(4)];
      noter(`taille ${largeur} ${hauteur}`);
      s.write(taille(1));
      change = true;
      for (const r of regards) if (r !== regard) r();
    }
  };
  s.on("error", () => {});
  s.on("data", (d) => {
    recu = Buffer.concat([recu, d]);
    for (;;) {
      const n = { version: 12, securite: 1, partage: 1 }[etape] ?? (recu.length && longueur());
      if (!n || recu.length < n) return;
      const m = recu.subarray(0, n);
      recu = recu.subarray(n);
      if (etape === "version") {
        s.write(Buffer.from([1, 1]));
        etape = "securite";
      } else if (etape === "securite") {
        s.write(Buffer.alloc(4));
        etape = "partage";
      } else if (etape === "partage") {
        const b = Buffer.alloc(24);
        b.writeUInt16BE(largeur, 0);
        b.writeUInt16BE(hauteur, 2);
        b.set([32, 24, 0, 1, 0, 255, 0, 255, 0, 255, 0, 8, 16], 4);
        b.writeUInt32BE(6, 20);
        s.write(Buffer.concat([b, Buffer.from("Binome")]));
        etape = "marche";
      } else message(m);
    }
  });
  s.write("RFB 003.008\n");
});
serveur.listen(socket);

const guet = setInterval(() => {
  if (existsSync("fenetre")) writeFileSync(`${socket}.prete`, "");
  else rmSync(`${socket}.prete`, { force: true });
}, 50);
const enfant = spawn(programme, suite, { stdio: "inherit", env: { ...process.env, DISPLAY: ":7" } });
enfant.on("exit", (code) => {
  clearInterval(guet);
  process.exit(code ?? 1);
});
for (const signal of ["SIGTERM", "SIGINT"]) process.on(signal, () => enfant.kill(signal));
