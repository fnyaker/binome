#!/usr/bin/env bash
# Assemble un .binome-plugin à partir du gabarit d'une appli et de son build.
# Usage : emballer.sh <wordcraft|gridcraft|deckcraft|photocraft> <dossier du build> <sortie.binome-plugin>
# Le build est ce que rend compiler.sh : <appli>-web.js, <appli>-web_bg.wasm, snippets/,
# licences/, et le programme pour les agents si l'appli en a un (`outil`).
set -euo pipefail

ici=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
part=io.github.fnyaker.binome
non() { echo "emballer.sh : $*" >&2; exit 1; }

[ $# -eq 3 ] || non "usage : emballer.sh <appli> <dossier du build> <sortie.binome-plugin>"
appli=$1 build=$2
[[ $appli =~ ^[a-z]+$ && -f $ici/$appli/appli.json ]] || non "Appli inconnue : « $appli »."
champ() { node -p 'JSON.parse(require("fs").readFileSync(process.argv[1], "utf8"))[process.argv[2]] ?? ""' "$1" "$2"; }
outil=$(champ "$ici/$appli/appli.json" outil)
for f in "$appli-web.js" "$appli-web_bg.wasm" licences/{LICENSE-MIT,LICENSE-APACHE,NOTICE,ATTRIBUTION.md,BIBLIOTHEQUES-RUST.txt} ${outil:+"$outil-x86_64"}; do
  [ -f "$build/$f" ] || non "Il manque $f dans « $build »."
done
mkdir -p "$(dirname "$3")"
sortie=$(cd "$(dirname "$3")" && pwd)/$(basename "$3")

travail=$(mktemp -d)
trap 'rm -rf "$travail"' EXIT
paquet=$travail/paquet
fichiers=$paquet/$part/fichiers

cp -R "$ici/$appli/paquet" "$paquet"
mkdir -p "$fichiers"
cp -R "$build/licences" "$paquet/"
cp "$build/$appli-web.js" "$fichiers/"
[ ! -d "$build/snippets" ] || cp -R "$build/snippets" "$fichiers/"
[ -z "$outil" ] || cp "$build/$outil-x86_64" "$paquet/outils/"
node "$ici/sections.mjs" "$build/$appli-web_bg.wasm" "$fichiers/$appli-web_bg.wasm"

sed -e "s|@NOM@|$(champ "$ici/$appli/appli.json" nom)|g" \
  -e "s|@COMMIT@|$(champ "$ici/$appli/appli.json" commit)|g" \
  -e "s|@DEPOT@|$(champ "$paquet/plugin.json" repository)|g" \
  "$ici/commun/AVIS.md" >"$paquet/AVIS.md"

carte=$paquet/$part/modeles/$(champ "$ici/$appli/appli.json" modele)
cp "$ici/commun/carte.html" "$ici/commun/carte.css" "$carte/"
node - "$ici" "$appli" "$fichiers/$appli-web_bg.wasm" >"$carte/carte.js" <<'JS'
const { existsSync, readFileSync, statSync } = require("fs");
const [, , ici, appli, wasm] = process.argv;
const { id, nom, formats, exemple, memoire, calques } = JSON.parse(readFileSync(`${ici}/${appli}/appli.json`, "utf8"));
const commun = (f) => readFileSync(`${ici}/commun/${f}`, "utf8");
process.stdout.write(`const APPLI = ${JSON.stringify({ id, nom, formats, exemple, memoire, calques, poids: statSync(wasm).size })};\n`);
const pont = `${ici}/${appli}/pont.js`;
process.stdout.write(commun("logique.js") + (existsSync(pont) ? readFileSync(pont, "utf8") : commun("pont.js")) + commun("carte.js"));
JS
# Ses textes dans les autres langues (docs/sdk-cartes.md § 4).
node - "$ici/commun/en.json" "$carte/modele.json" <<'JS'
const { readFileSync, writeFileSync } = require("fs");
const [en, modele] = process.argv.slice(2).map((f) => JSON.parse(readFileSync(f, "utf8")));
modele.manifeste.textes = { en };
writeFileSync(process.argv[3], `${JSON.stringify(modele, null, 2)}\n`);
JS

# Le même build donne le même fichier : dates, droits et ordre fixes.
find "$paquet" -type d -exec chmod 755 {} +
find "$paquet" -type f -exec chmod 644 {} + -exec touch -h -d '2026-01-01T00:00:00Z' {} +
[ -z "$outil" ] || chmod 755 "$paquet"/outils/*
(cd "$paquet" && find . -type f -printf '%P\n' | LC_ALL=C sort | TZ=UTC zip -q -9 -X -@ "$travail/sortie.zip")
mv "$travail/sortie.zip" "$sortie"
echo "$sortie : $(stat -c %s "$sortie") octets, sha256 $(sha256sum "$sortie" | cut -d' ' -f1)"
