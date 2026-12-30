#!/usr/bin/env bash
# Compile une appli pour le web depuis ses sources, au commit de son appli.json.
# Usage : compiler.sh <wordcraft|gridcraft|deckcraft|photocraft> <dossier de travail> <sortie>
#
# Compter un quart d'heure et une dizaine de Gio de disque par appli. Il faut git,
# node, et Rust 1.95 ou plus (rustup target add wasm32-unknown-unknown) ;
# musl-tools aussi pour une appli qui a un programme pour les agents (`outil`).
# Le résultat va dans <sortie>, avec ses licences, prêt pour emballer.sh.
set -euo pipefail

ici=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
non() { echo "compiler.sh : $*" >&2; exit 1; }

[ $# -eq 3 ] || non "usage : compiler.sh <appli> <dossier de travail> <sortie>"
appli=$1
[[ $appli =~ ^[a-z]+$ && -f $ici/$appli/appli.json ]] || non "Appli inconnue : « $appli »."
mkdir -p "$2" "$3"
travail=$(cd "$2" && pwd) sortie=$(cd "$3" && pwd)

champ() { node -p 'JSON.parse(require("fs").readFileSync(process.argv[1], "utf8"))[process.argv[2]] ?? ""' "$ici/$appli/appli.json" "$1"; }

# Un dépôt à un commit fixe, sans son histoire.
prendre() {
  local depot=$1 commit=$2 dossier=$travail/$1
  [ -d "$dossier/.git" ] || git init -q "$dossier"
  git -C "$dossier" fetch -q --depth 1 "https://github.com/storytold/$depot" "$commit"
  git -C "$dossier" checkout -q --detach "$commit"
}
prendre "$appli" "$(champ commit)"
sources=$travail/$appli

# Les traductions de l'interface et, pour WordCraft, les données d'orthographe et
# de césure, au commit que l'appli demande. Une version sans craft-i18n.rev a les
# siennes dans ses sources.
i18n=-
unset CRAFT_I18N_DIR
if [ -f "$sources/craft-i18n.rev" ]; then
  commit=$(tr -d '[:space:]' <"$sources/craft-i18n.rev")
  [[ $commit =~ ^[0-9a-f]{40}([0-9a-f]{24})?$ ]] || non "craft-i18n.rev illisible : « $commit »."
  prendre craft-i18n "$commit"
  i18n=$travail/craft-i18n
  export CRAFT_I18N_DIR=$i18n
fi

# Celui du Cargo.lock de l'appli, à la version exacte, sinon le module ne s'ouvre pas.
voulue=$(sed -n '/^name = "wasm-bindgen"$/{n;s/^version = "\(.*\)"$/\1/p}' "$sources/Cargo.lock")
[[ $voulue =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || non "wasm-bindgen introuvable dans Cargo.lock."
export PATH=$travail/outils/bin:$PATH
[ "$(wasm-bindgen --version 2>/dev/null)" = "wasm-bindgen $voulue" ] ||
  cargo install wasm-bindgen-cli --version "$voulue" --locked --force --root "$travail/outils"

rm -rf "$sortie/snippets" "$sortie/licences"
# Avant de compiler : une licence à lire arrête tout, autant le savoir tout de suite.
outil=$(champ outil)
[[ $outil =~ ^[a-z-]*$ ]] || non "Outil illisible : « $outil »."
musl=x86_64-unknown-linux-musl
if [ -n "$outil" ]; then
  [ "$(uname -m)" = x86_64 ] || non "Compile sur un processeur x86_64."
  musl-gcc --version >/dev/null 2>&1 || non "Il manque musl-gcc (paquet musl-tools)."
  # Depuis les sources : elles choisissent leur version de Rust.
  (cd "$sources" && rustup target add "$musl")
fi
node "$ici/licences.mjs" "$sources" "$i18n" "$sortie/licences" "$appli-web" $outil
# `profil` : celui que ses auteurs prennent pour le navigateur, s'il n'est pas « release ».
profil=$(champ profil)
[[ $profil =~ ^[a-z-]*$ ]] || non "Profil illisible : « $profil »."
(cd "$sources" && cargo build --profile "${profil:-release}" --locked --target wasm32-unknown-unknown -p "$appli-web")
wasm-bindgen --target web --weak-refs --no-typescript --out-dir "$sortie" \
  "$sources/target/wasm32-unknown-unknown/${profil:-release}/$appli-web.wasm"
# Le programme sans fenêtre que les agents pilotent, sans la carte graphique que
# leur conteneur n'a pas. Avec musl, il emporte tout : lié à la glibc de cette
# machine, il refuserait de partir dans un conteneur au système plus ancien.
if [ -n "$outil" ]; then
  (cd "$sources" && cargo build --release --locked --target "$musl" -p "$outil" --no-default-features)
  strip -o "$sortie/$outil-x86_64" "$sources/target/$musl/release/$outil"
  entete=$(readelf -lW "$sortie/$outil-x86_64")
  [[ $entete != *INTERP* ]] || non "$outil dépend du système où il a été compilé."
fi
echo "Fait. Ensuite : $ici/emballer.sh $appli $sortie <sortie.binome-plugin>"
