#!/usr/bin/env bash
# Compile une appli pour le web depuis ses sources, au commit de son appli.json.
# Usage : compiler.sh <wordcraft|gridcraft|deckcraft> <dossier de travail> <sortie>
#
# Compter un quart d'heure et une dizaine de Gio de disque par appli. Il faut :
#   - git, node, et Rust 1.95 ou plus (rustup target add wasm32-unknown-unknown) ;
#   - wasm-bindgen dans la version exacte du Cargo.lock de l'appli, dite par appli.json :
#     cargo install wasm-bindgen-cli --version <version> --locked
# Le résultat va dans <sortie>, prêt pour emballer.sh.
set -euo pipefail

ici=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
non() { echo "compiler.sh : $*" >&2; exit 1; }

[ $# -eq 3 ] || non "usage : compiler.sh <appli> <dossier de travail> <sortie>"
appli=$1
[[ $appli =~ ^[a-z]+$ && -f $ici/$appli/appli.json ]] || non "Appli inconnue : « $appli »."
mkdir -p "$2" "$3"
travail=$(cd "$2" && pwd) sortie=$(cd "$3" && pwd)

champ() { node -p 'JSON.parse(require("fs").readFileSync(process.argv[1], "utf8"))[process.argv[2]]' "$ici/$appli/appli.json" "$1"; }
voulue=$(champ wasmBindgen)
[ "$(wasm-bindgen --version 2>/dev/null)" = "wasm-bindgen $voulue" ] ||
  non "Il faut wasm-bindgen $voulue : cargo install wasm-bindgen-cli --version $voulue --locked"

# Un dépôt à un commit fixe, sans son histoire.
prendre() {
  local depot=$1 commit=$2 dossier=$travail/$1
  [ -d "$dossier/.git" ] || git init -q "$dossier"
  git -C "$dossier" fetch -q --depth 1 "https://github.com/storytold/$depot" "$commit"
  git -C "$dossier" checkout -q --detach "$commit"
}
prendre "$appli" "$(champ commit)"
# Les traductions de l'interface et, pour WordCraft, les données d'orthographe et
# de césure. Sans elles l'appli se compile quand même, mais appauvrie. Le commit est
# celui que l'appli demande (son fichier craft-i18n.rev).
prendre craft-i18n "$(champ i18n)"
export CRAFT_I18N_DIR=$travail/craft-i18n

(cd "$travail/$appli" && cargo build --release --locked --target wasm32-unknown-unknown -p "$appli-web")
wasm-bindgen --target web --weak-refs --no-typescript --out-dir "$sortie" \
  "$travail/$appli/target/wasm32-unknown-unknown/release/$appli-web.wasm"
echo "Fait. Ensuite : $ici/emballer.sh $appli $sortie <sortie.binome-plugin>"
