// Un plugin fait sur place pour les essais (docs/plugins.md) : deux cartes et un
// module, sans dépendance.
import { createHash } from "node:crypto";
import { crc32 } from "node:zlib";

const PART = "io.github.fnyaker.binome";

/** Un zip sans compression : de quoi faire un paquet sans dépendance. */
function zip(fichiers: Record<string, string>): Buffer {
  const locaux: Buffer[] = [];
  const centre: Buffer[] = [];
  let place = 0;
  for (const [chemin, texte] of Object.entries(fichiers)) {
    const [nom, corps] = [Buffer.from(chemin), Buffer.from(texte)];
    // Version, drapeaux (noms en UTF-8), sans compression, date, CRC, tailles, longueur du nom.
    const commun = Buffer.alloc(26);
    commun.writeUInt16LE(20, 0);
    commun.writeUInt16LE(0x0800, 2);
    commun.writeUInt16LE(0x21, 8);
    commun.writeUInt32LE(crc32(corps), 10);
    commun.writeUInt32LE(corps.length, 14);
    commun.writeUInt32LE(corps.length, 18);
    commun.writeUInt16LE(nom.length, 22);
    const local = Buffer.concat([Buffer.from("PK\x03\x04", "latin1"), commun, nom, corps]);
    const fin = Buffer.alloc(14);
    fin.writeUInt32LE(place, 10);
    centre.push(Buffer.concat([Buffer.from("PK\x01\x02", "latin1"), Buffer.from([20, 0]), commun, fin, nom]));
    locaux.push(local);
    place += local.length;
  }
  const repertoire = Buffer.concat(centre);
  const bout = Buffer.alloc(22);
  bout.write("PK\x05\x06", "latin1");
  bout.writeUInt16LE(centre.length, 8);
  bout.writeUInt16LE(centre.length, 10);
  bout.writeUInt32LE(repertoire.length, 12);
  bout.writeUInt32LE(place, 16);
  return Buffer.concat([...locaux, repertoire, bout]);
}

const contenu = (nom: string, titre: string): Record<string, string> => ({
  "plugin.json": JSON.stringify({
    $schema: "https://agent-plugins.org/schemas/1.1.0/plugin.schema.json",
    name: nom,
    version: "1.2.0",
    description: "Une carte dont le texte vient d'un module.",
    author: { name: "Léa" },
    license: "MIT",
    extensions: { [PART]: { format: 1, binome: ">=0.1", ouvre: [{ motif: `**/*.${nom}`, modele: "lecteur", parametre: "fichier" }] } },
  }),
  "mcp.json": JSON.stringify({ mcpServers: { [`${nom}-outils`]: { command: "true" } } }),
  [`${PART}/modeles/salut/modele.json`]: JSON.stringify({
    id: "salut",
    nom: titre,
    version: 1,
    description: "Dit ce que dit son module.",
    largeur: 320,
    hauteur: 200,
    parametres: [],
  }),
  [`${PART}/modeles/salut/carte.html`]: '<p id="t">Chargement</p>',
  [`${PART}/modeles/salut/carte.js`]:
    'import(binome.plugin.adresse("textes/salut.js")).then((m) => { document.getElementById("t").textContent = m.dire(binome.plugin.nom); });',
  [`${PART}/modeles/lecteur/modele.json`]: JSON.stringify({
    id: "lecteur",
    nom: `Lecteur ${nom}`,
    version: 1,
    description: "Dit le fichier qu'on lui donne.",
    largeur: 320,
    hauteur: 200,
    parametres: [{ nom: "fichier", libelle: "Fichier", sorte: "fichier", defaut: "" }],
    manifeste: { fichiers: ["{{fichier}}"] },
  }),
  [`${PART}/modeles/lecteur/carte.html`]:
    '<p id="chemin"></p><p id="contenu"></p><input aria-label="Texte" oninput="binome.travail(true)"><button onclick="binome.travail(false)">Enregistrer</button>',
  [`${PART}/modeles/lecteur/carte.js`]: [
    'const chemin = binome.parametres.lire("fichier");',
    'document.getElementById("chemin").textContent = chemin;',
    'binome.fichiers.lire(chemin).then((t) => { document.getElementById("contenu").textContent = typeof t === "string" ? t : new TextDecoder().decode(t); });',
  ].join("\n"),
  [`${PART}/fichiers/textes/salut.js`]: "export const dire = (nom) => `Bonjour depuis le module de ${nom}`;",
});

export const plugin = (nom: string, titre: string): Buffer => zip(contenu(nom, titre));

const court = (n: number) => {
  const b = Buffer.alloc(8);
  b.writeBigUInt64LE(BigInt(n));
  return b;
};

/** L'empreinte que le moteur lui trouvera : chemins, droit d'exécution, octets. */
function empreinte(fichiers: Record<string, string>): string {
  const h = createHash("sha256");
  for (const chemin of Object.keys(fichiers).sort())
    h.update(court(Buffer.byteLength(chemin)))
      .update(chemin)
      .update(Buffer.of(0))
      .update(createHash("sha256").update(fichiers[chemin]).digest());
  return h.digest("hex");
}

/** Sa ligne au catalogue des plugins proposés. */
export const propose = (nom: string, adresse: string) => ({
  nom,
  titre: nom,
  version: "1.2.0",
  empreinte: empreinte(contenu(nom, nom)),
  adresse,
  description: "Proposé, pas encore là.",
  licence: "MIT",
  poids: plugin(nom, nom).length,
  ouvre: [{ motif: `**/*.${nom}`, modele: "lecteur", parametre: "fichier" }],
});
