// Un petit document pour essai-reel.mjs, écrit sans aucun logiciel :
//   node exemple.mjs <wordcraft|gridcraft|deckcraft|photocraft> <sortie>
import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { crc32, deflateSync } from "node:zlib";

const OD = "http://schemas.openxmlformats.org/officeDocument/2006";
const PAQUET = "http://schemas.openxmlformats.org/package/2006";
const DE = "application/vnd.openxmlformats-officedocument";
const TETE = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n';
const liens = (...l) =>
  `<Relationships xmlns="${PAQUET}/relationships">${l.map(([genre, cible], i) => `<Relationship Id="rId${i + 1}" Type="${OD}/relationships/${genre}" Target="${cible}"/>`).join("")}</Relationships>`;
const types = (...l) =>
  `<Types xmlns="${PAQUET}/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/>${l.map(([nom, genre]) => `<Override PartName="/${nom}" ContentType="${genre}"/>`).join("")}</Types>`;

const P = `xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="${OD}/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"`;
const ARBRE = '<p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>';
const forme = (id, genre, y, haut, texte) =>
  `<p:sp><p:nvSpPr><p:cNvPr id="${id}" name="${genre}"/><p:cNvSpPr/><p:nvPr><p:ph type="${genre}"/></p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x="1000000" y="${y}"/><a:ext cx="10192000" cy="${haut}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="fr-FR" sz="3200"/><a:t>${texte}</a:t></a:r></a:p></p:txBody></p:sp>`;
const FORMES = forme(2, "ctrTitle", 1000000, 1800000, "Un essai") + forme(3, "subTitle", 3400000, 1600000, "Écrit sans logiciel");
const couleurs = ["dk1", "lt1", "dk2", "lt2", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6", "hlink", "folHlink"]
  .map((n, i) => `<a:${n}><a:srgbClr val="${["000000", "FFFFFF", "1F2937", "E5E7EB", "2563EB", "DC2626", "16A34A", "CA8A04", "7C3AED", "0891B2", "2563EB", "7C3AED"][i]}"/></a:${n}>`)
  .join("");
const police = (n) => `<a:${n}><a:latin typeface="Arial"/><a:ea typeface=""/><a:cs typeface=""/></a:${n}>`;
const plein = '<a:solidFill><a:schemeClr val="phClr"/></a:solidFill>';
const THEME = `<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="Essai"><a:themeElements><a:clrScheme name="Essai">${couleurs}</a:clrScheme><a:fontScheme name="Essai">${police("majorFont")}${police("minorFont")}</a:fontScheme><a:fmtScheme name="Essai"><a:fillStyleLst>${plein.repeat(3)}</a:fillStyleLst><a:lnStyleLst>${`<a:ln w="6350">${plein}</a:ln>`.repeat(3)}</a:lnStyleLst><a:effectStyleLst>${"<a:effectStyle><a:effectLst/></a:effectStyle>".repeat(3)}</a:effectStyleLst><a:bgFillStyleLst>${plein.repeat(3)}</a:bgFillStyleLst></a:fmtScheme></a:themeElements></a:theme>`;

const DOCUMENTS = {
  wordcraft: {
    "[Content_Types].xml": types(["word/document.xml", `${DE}.wordprocessingml.document.main+xml`], ["word/styles.xml", `${DE}.wordprocessingml.styles+xml`]),
    "_rels/.rels": liens(["officeDocument", "word/document.xml"]),
    "word/_rels/document.xml.rels": liens(["styles", "styles.xml"]),
    // Une police que WordCraft a : sinon il s'ouvre sur « police manquante ».
    "word/styles.xml": `<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="Inter" w:hAnsi="Inter" w:cs="Inter" w:eastAsia="Inter"/><w:sz w:val="24"/><w:lang w:val="fr-FR"/></w:rPr></w:rPrDefault></w:docDefaults><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style></w:styles>`,
    "word/document.xml": `<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>${["Un essai", "Écrit sans logiciel.", "Troisième ligne."].map((t) => `<w:p><w:r><w:t>${t}</w:t></w:r></w:p>`).join("")}<w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1417" w:right="1417" w:bottom="1417" w:left="1417" w:header="708" w:footer="708" w:gutter="0"/></w:sectPr></w:body></w:document>`,
  },
  gridcraft: {
    "[Content_Types].xml": types(["xl/workbook.xml", `${DE}.spreadsheetml.sheet.main+xml`], ["xl/worksheets/sheet1.xml", `${DE}.spreadsheetml.worksheet+xml`], ["xl/styles.xml", `${DE}.spreadsheetml.styles+xml`]),
    "_rels/.rels": liens(["officeDocument", "xl/workbook.xml"]),
    "xl/workbook.xml": `<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="${OD}/relationships"><sheets><sheet name="Essai" sheetId="1" r:id="rId1"/></sheets></workbook>`,
    "xl/_rels/workbook.xml.rels": liens(["worksheet", "worksheets/sheet1.xml"], ["styles", "styles.xml"]),
    "xl/styles.xml": `<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><fonts count="1"><font><sz val="11"/><name val="Calibri"/></font></fonts><fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills><borders count="1"><border/></borders><cellStyleXfs count="1"><xf/></cellStyleXfs><cellXfs count="1"><xf/></cellXfs></styleSheet>`,
    "xl/worksheets/sheet1.xml": `<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>Été</t></is></c><c r="B1"><v>12</v></c></row><row r="2"><c r="A2" t="inlineStr"><is><t>Hiver</t></is></c><c r="B2"><v>30</v></c></row></sheetData></worksheet>`,
  },
  deckcraft: {
    "[Content_Types].xml": types(
      ["ppt/presentation.xml", `${DE}.presentationml.presentation.main+xml`],
      ["ppt/slideMasters/slideMaster1.xml", `${DE}.presentationml.slideMaster+xml`],
      ["ppt/slideLayouts/slideLayout1.xml", `${DE}.presentationml.slideLayout+xml`],
      ["ppt/slides/slide1.xml", `${DE}.presentationml.slide+xml`],
      ["ppt/theme/theme1.xml", `${DE}.theme+xml`],
    ),
    "_rels/.rels": liens(["officeDocument", "ppt/presentation.xml"]),
    "ppt/presentation.xml": `<p:presentation ${P}><p:sldMasterIdLst><p:sldMasterId id="2147483648" r:id="rId1"/></p:sldMasterIdLst><p:sldIdLst><p:sldId id="256" r:id="rId2"/></p:sldIdLst><p:sldSz cx="12192000" cy="6858000"/><p:notesSz cx="6858000" cy="9144000"/></p:presentation>`,
    "ppt/_rels/presentation.xml.rels": liens(["slideMaster", "slideMasters/slideMaster1.xml"], ["slide", "slides/slide1.xml"], ["theme", "theme/theme1.xml"]),
    "ppt/theme/theme1.xml": THEME,
    "ppt/slideMasters/slideMaster1.xml": `<p:sldMaster ${P}><p:cSld><p:bg><p:bgPr><a:solidFill><a:schemeClr val="bg1"/></a:solidFill><a:effectLst/></p:bgPr></p:bg><p:spTree>${ARBRE}</p:spTree></p:cSld><p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/><p:sldLayoutIdLst><p:sldLayoutId id="2147483649" r:id="rId1"/></p:sldLayoutIdLst></p:sldMaster>`,
    "ppt/slideMasters/_rels/slideMaster1.xml.rels": liens(["slideLayout", "../slideLayouts/slideLayout1.xml"], ["theme", "../theme/theme1.xml"]),
    "ppt/slideLayouts/slideLayout1.xml": `<p:sldLayout ${P} type="title"><p:cSld name="Titre"><p:spTree>${ARBRE}${FORMES}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sldLayout>`,
    "ppt/slideLayouts/_rels/slideLayout1.xml.rels": liens(["slideMaster", "../slideMasters/slideMaster1.xml"]),
    "ppt/slides/slide1.xml": `<p:sld ${P}><p:cSld><p:spTree>${ARBRE}${FORMES}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>`,
    "ppt/slides/_rels/slide1.xml.rels": liens(["slideLayout", "../slideLayouts/slideLayout1.xml"]),
  },
};

/** Une image PNG : un fond bleu, un carré blanc. */
function png(largeur, hauteur) {
  const bloc = (nom, corps) => {
    const b = Buffer.concat([Buffer.alloc(4), Buffer.from(nom), corps, Buffer.alloc(4)]);
    b.writeUInt32BE(corps.length, 0);
    b.writeUInt32BE(crc32(b.subarray(4, -4)), b.length - 4);
    return b;
  };
  const entete = Buffer.from([0, 0, 0, 0, 0, 0, 0, 0, 8, 2, 0, 0, 0]);
  entete.writeUInt32BE(largeur, 0);
  entete.writeUInt32BE(hauteur, 4);
  const lignes = Buffer.alloc(hauteur * (1 + largeur * 3));
  for (let y = 0; y < hauteur; y++)
    for (let x = 0; x < largeur; x++) {
      const dedans = x > largeur / 4 && x < largeur * 0.75 && y > hauteur / 4 && y < hauteur * 0.75;
      lignes.set(dedans ? [255, 255, 255] : [37, 99, 235], y * (1 + largeur * 3) + 1 + x * 3);
    }
  return Buffer.concat([Buffer.from("89504e470d0a1a0a", "hex"), bloc("IHDR", entete), bloc("IDAT", deflateSync(lignes)), bloc("IEND", Buffer.alloc(0))]);
}

export function exemple(appli, sortie) {
  if (appli === "photocraft") return writeFileSync(sortie, png(800, 600));
  const d = mkdtempSync(join(tmpdir(), "exemple-"));
  try {
    const noms = Object.keys(DOCUMENTS[appli]);
    for (const nom of noms) {
      mkdirSync(dirname(join(d, nom)), { recursive: true });
      writeFileSync(join(d, nom), TETE + DOCUMENTS[appli][nom]);
    }
    rmSync(sortie, { force: true });
    execFileSync("zip", ["-q", "-X", resolve(sortie), ...noms], { cwd: d });
  } finally {
    rmSync(d, { recursive: true });
  }
}
if (process.argv[1] === fileURLToPath(import.meta.url)) exemple(process.argv[2], process.argv[3]);
